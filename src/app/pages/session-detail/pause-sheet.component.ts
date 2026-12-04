import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NowService } from '../../core/now.service';
import { PauseBackground, PausePreview, PauseWork } from '../../core/usage-guard';
import { IconComponent, IconName } from '../../shared/icon.component';
import { SheetComponent } from '../../shared/sheet.component';
import { formatDuration, resetClock } from '../../shared/util';
import { SessionContext } from './session-context';

/** One piece of work the sheet lists. */
interface WorkLine {
  icon: IconName;
  label: string;
  since: string;
}

/**
 * *Pause* asks first when something important runs in the session (the
 * preview's `confirm`: a step of its turn, an answer it waits for, background
 * agents, workflows or commands): what runs, when it would stop — once its
 * step is done (the default: nothing is cut off halfway), at its next tool
 * call (a session started elsewhere, through the plugin), or now — what its
 * background agents do (finish their work, or stop with it when Mother
 * Claude runs the session), and what waits while it is paused. Nothing is
 * lost: the resume tells Claude what stopped. Open while
 * `SessionContext.pauseAsk` is set; the answer goes through
 * `SessionContext.confirmPause`.
 */
@Component({
  selector: 'mc-pause-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, SheetComponent, TPipe],
  template: `
    <mc-sheet [open]="!!ctx.pauseAsk()" [title]="title()" (closed)="close()">
      @if (ctx.pauseAsk(); as p) {
        <div class="pause">
          <p class="lead">{{ lead() }}</p>

          @if (p.step; as st) {
            <div class="step" role="group" [attr.aria-label]="'Its current step' | t">
              <mc-icon name="activity" [size]="16" />
              <span class="st">
                <span class="sl"
                  ><strong>{{ st.tool }}</strong
                  >{{ st.detail ? ' ' + st.detail : '' }}</span
                >
                @if (stepMeta(); as meta) {
                  <span class="muted small">{{ meta }}</span>
                }
              </span>
            </div>
          }

          @if (p.waiting) {
            <p class="notice warn small" role="note">
              {{
                'It waits for an answer (a permission or a question). Pausing withdraws it; when you resume it, Claude goes on and asks again if it still needs to.'
                  | t
              }}
            </p>
          }

          @if (work().length) {
            <h3>{{ 'Background work' | t }}</h3>
            <ul class="work">
              @for (w of work(); track $index) {
                <li>
                  <mc-icon [name]="w.icon" [size]="14" />
                  <span class="wl">{{ w.label }}</span>
                  @if (w.since) {
                    <span class="muted small">{{ w.since }}</span>
                  }
                </li>
              }
            </ul>
            @if (p.canStopBackground) {
              <div class="whens" role="radiogroup" [attr.aria-label]="'Its background agents' | t">
                <label class="when">
                  <input
                    type="radio"
                    name="pause-bg"
                    value="wait"
                    [checked]="background() === 'wait'"
                    [disabled]="ctx.pauseBusy()"
                    (change)="background.set('wait')"
                  />
                  <span
                    >{{ 'Let them finish' | t }}
                    <span class="muted small">{{
                      '— their results wait for the resume (they still use your plan)' | t
                    }}</span></span
                  >
                </label>
                <label class="when">
                  <input
                    type="radio"
                    name="pause-bg"
                    value="stop"
                    [checked]="background() === 'stop'"
                    [disabled]="ctx.pauseBusy()"
                    (change)="background.set('stop')"
                  />
                  <span
                    >{{ 'Stop them too' | t }}
                    <span class="muted small">{{
                      '— the resume tells Claude to start them again' | t
                    }}</span></span
                  >
                </label>
              </div>
            } @else if (p.agents.length || p.workflows.length) {
              <p class="muted small">
                {{
                  'Its background agents finish their work. A turn their results start is stopped at its next tool call, and Claude reads them when you resume it.'
                    | t
                }}
              </p>
            }
            @if (p.shells.length) {
              <p class="muted small">
                {{ 'Background commands keep running; their output waits for the resume.' | t }}
              </p>
            }
          }

          <h3>{{ 'While it is paused' | t }}</h3>
          <ul class="waits">
            @if (runText(); as r) {
              <li>{{ r }}</li>
            }
            @if (p.scheduled) {
              <li>
                {{
                  p.scheduled === 1
                    ? ('Its scheduled prompt waits until you resume it.' | t)
                    : ('Its {n} scheduled prompts wait until you resume it.'
                      | t: { n: p.scheduled })
                }}
              </li>
            }
            @if (p.queued) {
              <li data-test="queued">
                {{
                  p.queued === 1
                    ? ('The message waiting behind its turn is held, and goes to it when it goes on.'
                      | t)
                    : ('The {n} messages waiting behind its turn are held, and go to it when it goes on.'
                      | t: { n: p.queued })
                }}
              </li>
            }
            <li>
              {{
                'Nothing starts a new turn: wakeups and background results wait for the resume, and other sessions can’t message it.'
                  | t
              }}
            </li>
            <li>
              {{
                'Nothing is lost: its conversation, files and to-do list stay as they are, and the resume tells Claude exactly what stopped. A message you send resumes it too.'
                  | t
              }}
            </li>
          </ul>

          <div class="row acts">
            @if (p.moment === 'afterStep') {
              <button
                class="btn primary"
                type="button"
                data-act="after-step"
                [disabled]="ctx.pauseBusy()"
                (click)="go(false)"
              >
                {{ 'Pause after this step' | t }}
              </button>
              <button
                class="btn"
                type="button"
                data-act="now"
                [disabled]="ctx.pauseBusy()"
                [title]="'Stop its step now: Claude is told to check whether it finished' | t"
                (click)="go(true)"
              >
                {{ 'Pause now' | t }}
              </button>
            } @else {
              <button
                class="btn primary"
                type="button"
                data-act="pause"
                [disabled]="ctx.pauseBusy()"
                (click)="go(false)"
              >
                {{ 'Pause' | t }}
              </button>
            }
            <button class="btn ghost" type="button" [disabled]="ctx.pauseBusy()" (click)="close()">
              {{ 'Cancel' | t }}
            </button>
          </div>
        </div>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .pause {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
      }
      .lead {
        margin: 0;
      }
      h3 {
        margin: 0.4rem 0 0;
        font-size: 0.9rem;
      }
      .step {
        display: flex;
        align-items: flex-start;
        gap: 0.5rem;
        padding: 0.5rem 0.65rem;
        border: 1px solid var(--border);
        border-left: 4px solid var(--accent);
        border-radius: var(--radius-sm);
      }
      .step mc-icon {
        flex: 0 0 auto;
        margin-top: 0.15rem;
        color: var(--accent-text);
      }
      .st {
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 0.1rem;
      }
      .sl {
        overflow-wrap: anywhere;
      }
      .work,
      .waits {
        margin: 0;
        padding: 0;
        list-style: none;
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        font-size: 0.9rem;
      }
      .work li {
        display: flex;
        align-items: center;
        gap: 0.4rem;
        min-width: 0;
      }
      .work mc-icon {
        flex: 0 0 auto;
        color: var(--muted);
      }
      .wl {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .waits li {
        padding-left: 1rem;
        position: relative;
      }
      .waits li::before {
        content: '·';
        position: absolute;
        left: 0.3rem;
        color: var(--muted);
      }
      .whens {
        display: flex;
        flex-direction: column;
        gap: 0.2rem;
      }
      .when {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        min-height: var(--tap);
        cursor: pointer;
      }
      .notice {
        margin: 0;
      }
      .acts {
        margin-top: 0.4rem;
      }
    `,
  ],
})
export class PauseSheetComponent {
  protected readonly ctx = inject(SessionContext);
  private readonly clock = inject(NowService);

  /** What its background agents and workflows do. */
  protected readonly background = signal<PauseBackground>('wait');

  constructor() {
    // Each time it opens, its background work finishes by default.
    effect(() => {
      if (this.ctx.pauseAsk()) this.background.set('wait');
    });
  }

  protected readonly title = computed(() => {
    const p = this.ctx.pauseAsk();
    return p ? tr('Pause “{name}”?', { name: p.name }) : '';
  });

  /** When it would stop, in a sentence. */
  protected readonly lead = computed(() => {
    const p = this.ctx.pauseAsk();
    if (!p) return '';
    switch (p.moment) {
      case 'afterStep':
        return tr(
          'It is in the middle of a step. Mother Claude waits until the step is done, then pauses it, so nothing is cut off halfway.',
        );
      case 'nextTool':
        return tr(
          'It runs elsewhere, through Mother Claude’s plugin: it stops at its next tool call, once its current step is done.',
        );
    }
    if (p.waiting) return tr('Pausing stops its turn now.');
    if (p.working) {
      return tr('Claude is thinking or writing, with no step running: it stops now.');
    }
    return tr('Its turn is over, but work it started still runs in the background.');
  });

  /** "running for 2m 05s · and 1 more beside it". */
  protected readonly stepMeta = computed(() => {
    const st = this.ctx.pauseAsk()?.step;
    if (!st) return '';
    const parts: string[] = [];
    if (st.since) {
      parts.push(
        tr('running for {time}', {
          time: formatDuration(Math.max(0, this.clock.now() - st.since)),
        }),
      );
    }
    if (st.more) parts.push(tr('and {n} more beside it', { n: st.more }));
    return parts.join(' · ');
  });

  protected readonly work = computed<WorkLine[]>(() => {
    const p = this.ctx.pauseAsk();
    if (!p) return [];
    const now = this.clock.now();
    const line = (icon: IconName, fallback: string) => (w: PauseWork) => ({
      icon,
      label: w.label || fallback,
      since: w.since ? tr('for {time}', { time: formatDuration(Math.max(0, now - w.since)) }) : '',
    });
    return [
      ...p.agents.map(line('agents', tr('Background agent'))),
      ...p.workflows.map(line('workflow', tr('Workflow'))),
      ...p.shells.map(line('terminal', tr('Background command'))),
    ];
  });

  protected readonly runText = computed(() => {
    const p: PausePreview | null = this.ctx.pauseAsk();
    if (!p?.run && !p?.runAt) return '';
    const time = p.runAt ? resetClock(p.runAt, this.clock.now()) : '';
    if (p.run && time) return tr('Its scheduled run “{run}” ({time}) waits.', { run: p.run, time });
    if (p.run) return tr('Its scheduled run “{run}” waits.', { run: p.run });
    return tr('Its scheduled run waits.');
  });

  protected go(now: boolean): void {
    void this.ctx.confirmPause(now, this.background());
  }

  protected close(): void {
    if (!this.ctx.pauseBusy()) this.ctx.pauseAsk.set(null);
  }
}
