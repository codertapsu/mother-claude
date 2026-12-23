import { ChangeDetectionStrategy, Component, computed, inject, input, output } from '@angular/core';

import { ApiError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NowService } from '../../core/now.service';
import { PausePreview, PauseWork, normalizePausePreview } from '../../core/usage-guard';
import { IconComponent, IconName } from '../../shared/icon.component';
import { SheetComponent } from '../../shared/sheet.component';
import { formatDuration } from '../../shared/util';

/** A role whose session works, as `409 confirm_pause` shows it. */
export interface RoleToPause {
  role: string;
  title: string;
  /** Its team's label, when several teams pause at once. */
  label?: string;
  preview: PausePreview;
}

/** The roles a team's pause asks about first (`409 confirm_pause`); null
 * for any other error. */
export function rolesToPause(e: unknown): RoleToPause[] | null {
  if (!(e instanceof ApiError) || e.code !== 'confirm_pause') return null;
  const raw = e.extra['roles'];
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((x: unknown) => {
    const r = (x && typeof x === 'object' ? x : {}) as Record<string, unknown>;
    const role = typeof r['role'] === 'string' ? r['role'] : '';
    if (!role) return [];
    const title = typeof r['title'] === 'string' && r['title'] ? r['title'] : role;
    const label = typeof r['label'] === 'string' && r['label'] ? { label: r['label'] } : {};
    return [{ role, title, ...label, preview: normalizePausePreview(r['preview']) }];
  });
}

/** One piece of background work a role's line lists. */
interface WorkLine {
  icon: IconName;
  label: string;
  since: string;
}

/**
 * *Pause the team* asks first when work runs in its sessions (`409
 * confirm_pause`): per role, the step it runs, an answer it waits for, its
 * background work and the messages queued behind its turn; then when they
 * stop — once each step is done (the default: nothing is cut off halfway)
 * or now — and what waits while the team is paused. The page sends the
 * answer (`confirmed`).
 */
@Component({
  selector: 'mc-team-pause-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, SheetComponent, TPipe],
  template: `
    <mc-sheet
      [open]="!!roles()"
      [title]="whole() ? ('Pause the whole application?' | t) : ('Pause the team?' | t)"
      (closed)="close()"
    >
      @if (roles(); as list) {
        <div class="pause">
          <p class="lead">{{ lead() }}</p>

          <ul class="roles">
            @for (r of list; track $index) {
              <li class="ask" [attr.data-role]="r.role">
                <strong>{{ r.label ? r.label + ' · ' + r.title : r.title }}</strong>
                @if (r.preview.step; as st) {
                  <div class="step">
                    <mc-icon name="activity" [size]="14" />
                    <span class="st">
                      <span class="sl"
                        ><strong>{{ st.tool }}</strong
                        >{{ st.detail ? ' ' + st.detail : '' }}</span
                      >
                      @if (stepMeta(r.preview); as meta) {
                        <span class="muted small">{{ meta }}</span>
                      }
                    </span>
                  </div>
                } @else if (r.preview.working && !r.preview.waiting) {
                  <span class="muted small">{{
                    'Claude is thinking or writing, with no step running: it stops now.' | t
                  }}</span>
                }
                @if (r.preview.waiting) {
                  <span class="small warn-text">{{
                    'It waits for an answer (a permission or a question). Pausing withdraws it; when you resume it, Claude goes on and asks again if it still needs to.'
                      | t
                  }}</span>
                }
                @let w = work(r.preview);
                @if (w.length) {
                  <ul class="work">
                    @for (x of w; track $index) {
                      <li>
                        <mc-icon [name]="x.icon" [size]="13" />
                        <span class="wl">{{ x.label }}</span>
                        @if (x.since) {
                          <span class="muted small">{{ x.since }}</span>
                        }
                      </li>
                    }
                  </ul>
                }
                @if (r.preview.queued) {
                  <span class="muted small" data-test="queued">{{
                    r.preview.queued === 1
                      ? ('The message waiting behind its turn is held, and goes to it when it goes on.'
                        | t)
                      : ('The {n} messages waiting behind its turn are held, and go to it when it goes on.'
                        | t: { n: r.preview.queued })
                  }}</span>
                }
              </li>
            }
          </ul>
          @if (background()) {
            <p class="muted small">
              {{
                'Background agents and workflows finish their work; Claude reads their results when the team goes on. Background commands keep running.'
                  | t
              }}
            </p>
          }

          <h3>
            {{ whole() ? ('While its teams are paused' | t) : ('While the team is paused' | t) }}
          </h3>
          <ul class="waits">
            <li>
              {{
                'No role starts and no task is handed out: its roles take no new task until it goes on.'
                  | t
              }}
            </li>
            <li>
              {{
                'Messages and notices for its roles wait in the team, and reach them when it goes on.'
                  | t
              }}
            </li>
            <li>
              {{
                'A role session started elsewhere, or on another computer, is told to stop between steps.'
                  | t
              }}
            </li>
            <li>
              {{
                'Nothing is lost: when the team goes on, each session is told exactly what stopped.'
                  | t
              }}
            </li>
          </ul>

          <div class="row acts">
            @if (afterStep()) {
              <button
                class="btn primary"
                type="button"
                data-act="after-step"
                [disabled]="busy()"
                (click)="confirmed.emit(false)"
              >
                {{ 'Pause after each step' | t }}
              </button>
              <button
                class="btn"
                type="button"
                data-act="now"
                [disabled]="busy()"
                [title]="'Stop their steps now: Claude is told to check whether they finished' | t"
                (click)="confirmed.emit(true)"
              >
                {{ 'Pause now' | t }}
              </button>
            } @else {
              <button
                class="btn primary"
                type="button"
                data-act="pause"
                [disabled]="busy()"
                (click)="confirmed.emit(false)"
              >
                {{ whole() ? ('Pause all' | t) : ('Pause the team' | t) }}
              </button>
            }
            <button class="btn ghost" type="button" [disabled]="busy()" (click)="close()">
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
      .roles,
      .work,
      .waits {
        margin: 0;
        padding: 0;
        list-style: none;
        display: flex;
        flex-direction: column;
      }
      .roles {
        gap: 0.5rem;
      }
      .ask {
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        padding: 0.5rem 0.65rem;
        border: 1px solid var(--border);
        border-left: 4px solid var(--accent);
        border-radius: var(--radius-sm);
        min-width: 0;
      }
      .step {
        display: flex;
        align-items: flex-start;
        gap: 0.45rem;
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
      .warn-text {
        color: var(--amber);
      }
      .work {
        gap: 0.2rem;
        font-size: 0.85rem;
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
      .waits {
        gap: 0.25rem;
        font-size: 0.9rem;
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
      .muted,
      p {
        margin: 0;
      }
      .acts {
        margin-top: 0.4rem;
      }
    `,
  ],
})
export class TeamPauseSheetComponent {
  private readonly clock = inject(NowService);

  /** What works in the team's sessions, per role (null: closed). */
  readonly roles = input<RoleToPause[] | null>(null);
  /** Every team of an application pauses. */
  readonly whole = input(false);
  /** The page's action is under way. */
  readonly busy = input(false);
  /** Pause it: `true` at once, `false` once each step is done. */
  readonly confirmed = output<boolean>();
  readonly closed = output<void>();

  /** A role's step would be waited for. */
  protected readonly afterStep = computed(() =>
    (this.roles() ?? []).some((r) => r.preview.moment === 'afterStep'),
  );

  /** Some role has background work. */
  protected readonly background = computed(() =>
    (this.roles() ?? []).some(
      (r) => r.preview.agents.length || r.preview.workflows.length || r.preview.shells.length,
    ),
  );

  /** When it would stop, in a sentence. */
  protected readonly lead = computed(() => {
    if (this.whole()) {
      return this.afterStep()
        ? tr(
            'Work runs in sessions of its teams. Mother Claude waits until each step is done, then pauses that session, so nothing is cut off halfway; the other sessions pause at once.',
          )
        : tr('Work runs in sessions of its teams: pausing stops their turns now.');
    }
    return this.afterStep()
      ? tr(
          'Work runs in the team’s sessions. Mother Claude waits until each step is done, then pauses that session, so nothing is cut off halfway; the team’s other sessions pause at once.',
        )
      : tr('Work runs in the team’s sessions: pausing stops their turns now.');
  });

  /** "running for 2m 05s · and 1 more beside it". */
  protected stepMeta(p: PausePreview): string {
    const st = p.step;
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
  }

  protected work(p: PausePreview): WorkLine[] {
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
  }

  protected close(): void {
    if (!this.busy()) this.closed.emit();
  }
}
