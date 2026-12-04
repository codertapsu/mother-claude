import { ChangeDetectionStrategy, Component, computed, inject, input, output } from '@angular/core';
import { RouterLink } from '@angular/router';

import { TPipe } from '../core/i18n/t.pipe';
import { SessionSummary } from '../core/models';
import { NowService } from '../core/now.service';
import { sessionPaused } from '../core/usage-guard';
import { IconComponent } from './icon.component';
import { pausedWhat, pausedWhy } from './usage-paused';

/**
 * Under a session page's header while a pause holds that session — near a
 * plan limit (Settings › Usage limits) or by hand (*Pause*), here or on
 * another computer: why (its work was stopped, its scheduled run waits, or
 * it waits for a safe moment to pause), what stopped, and when it goes on.
 *
 * *Resume this session* (or *Resume*) resumes this session alone: the
 * account's other paused sessions stay paused (the banner above every page
 * resumes them all). While it waits for its safe moment: *Pause now* (its
 * step is cut off) and *Don't pause*. A message sent from the page resumes
 * it too, telling Claude what stopped. Nothing for a session no pause
 * holds. The page's `SessionContext` does what it asks (`askResume`,
 * `askPauseNow`).
 */
@Component({
  selector: 'mc-usage-paused-line',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, RouterLink, TPipe],
  template: `
    @if (paused(); as x) {
      <div class="upl" role="status" [class.pausing]="x.state === 'pausing'">
        <mc-icon [name]="icon()" [size]="16" />
        <span class="txt">
          <span class="why">{{ why() }}</span>
          @if (what(); as w) {
            <span class="what">{{ w }}</span>
          }
        </span>
        <span class="acts">
          @if (x.state === 'pausing') {
            @if (!x.nextTool) {
              <button
                class="btn small"
                type="button"
                data-act="pause-now"
                [disabled]="busy() || !canAct()"
                [title]="'Stop its step now: Claude is told to check whether it finished' | t"
                (click)="askPauseNow.emit()"
              >
                {{ 'Pause now' | t }}
              </button>
            }
            <button
              class="btn small ghost"
              type="button"
              data-act="resume"
              [disabled]="busy() || !canAct()"
              (click)="askResume.emit()"
            >
              {{ "Don't pause" | t }}
            </button>
          } @else {
            <button
              class="btn small"
              type="button"
              data-act="resume"
              [disabled]="busy() || !canAct()"
              [title]="
                x.kind === 'limit'
                  ? ('Resume only this session: the account’s other paused sessions stay paused'
                    | t)
                  : ('Claude is told what stopped and goes on' | t)
              "
              (click)="askResume.emit()"
            >
              {{ x.kind === 'limit' ? ('Resume this session' | t) : ('Resume' | t) }}
            </button>
            @if (x.kind === 'limit' && !machine()) {
              <a class="btn small ghost" routerLink="/settings" fragment="usage-limits">{{
                'Details' | t
              }}</a>
            }
          }
        </span>
      </div>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .upl {
        margin: 0 0.25rem 0.35rem;
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.35rem 0.6rem;
        padding: 0.4rem 0.65rem;
        border: 1px solid var(--amber-border);
        border-left: 4px solid var(--amber);
        border-radius: var(--radius-sm);
        background: var(--amber-soft);
        font-size: 0.85rem;
      }
      .upl mc-icon {
        flex: 0 0 auto;
        color: var(--amber);
      }
      .txt {
        flex: 1 1 14rem;
        min-width: 0;
        display: flex;
        flex-direction: column;
      }
      .what {
        font-size: 0.8rem;
        color: var(--muted);
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.35rem;
      }
    `,
  ],
})
export class UsagePausedLineComponent {
  private readonly clock = inject(NowService);

  /** The session (this computer's or another's). */
  readonly session = input.required<SessionSummary>();
  /** It runs on another computer (Settings there has the details). */
  readonly machine = input(false);
  /** An action is on its way. */
  readonly busy = input(false);
  /** Changes can be sent (live, and the other computer online). */
  readonly canAct = input(true);
  /** *Resume this session* / *Resume* / *Don't pause*. */
  readonly askResume = output<void>();
  /** *Pause now*: stop its step. */
  readonly askPauseNow = output<void>();

  protected readonly paused = computed(() => {
    const s = this.session();
    const x = sessionPaused(s);
    // A scheduled run waits only while its process runs.
    return x?.state === 'held' && !s.live ? null : x;
  });
  protected readonly icon = computed(() => {
    const state = this.paused()?.state;
    return state === 'held' ? 'clock' : state === 'pausing' ? 'hourglass' : 'pause';
  });
  protected readonly why = computed(() => {
    const x = this.paused();
    return x ? pausedWhy(x, this.clock.now()) : '';
  });
  protected readonly what = computed(() => {
    const x = this.paused();
    return x ? pausedWhat(x, this.clock.now()) : '';
  });
}
