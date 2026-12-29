import { Component, inject, input, output, signal } from '@angular/core';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import {
  NEED_LABELS,
  NeedKind,
  TeamNeedOf,
  needKey,
  needLink,
  needOnCapacity,
} from '../../core/teams';
import { LinkedTextComponent } from '../../shared/linked-text.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/** What answering a need is called on its button. */
const ACTIONS: Readonly<Record<NeedKind, string>> = {
  plan: 'Read the plan',
  review: 'Review it',
  finalReview: 'Review the change',
  roleRequest: 'Grant or decline',
  teamRequest: 'Start or decline',
  teamStopped: 'Open that team',
  question: 'Answer it',
  roleWaits: 'Capacity',
  roleFailed: 'Start it again',
  gate: 'Confirm the command',
  checkWaits: 'See the checks',
  budget: 'Capacity',
  stalled: 'See the role',
  outside: 'Open the task',
};

/** The badge tone of each kind: what you decide, or what went wrong. */
const TONES: Readonly<Record<NeedKind, string>> = {
  plan: 'accent',
  review: 'accent',
  finalReview: 'accent',
  roleRequest: 'accent',
  teamRequest: 'accent',
  teamStopped: 'warn',
  question: 'warn',
  roleWaits: 'warn',
  roleFailed: 'danger',
  gate: 'danger',
  checkWaits: 'warn',
  budget: 'warn',
  stalled: 'danger',
  outside: 'accent',
};

/**
 * What needs you (docs/TEAMS.md "What needs you"): each thing a team waits
 * for from you — its kind, what it is about, since when — and the way to
 * answer it. On the Teams page every running team's, each a link to where
 * it is answered (`links`); on a team's page its own, each asking the page
 * to do what answers it (`act`), but Capacity's, which stay links.
 */
@Component({
  selector: 'mc-team-needs',
  imports: [LinkedTextComponent, RouterLink, TimeAgoComponent, TPipe],
  template: `
    @if (needs().length) {
      <section class="needs" aria-labelledby="needs-you">
        <h2 id="needs-you">
          {{ 'Needs you' | t }} <span class="badge warn count">{{ needs().length }}</span>
        </h2>
        <ul>
          @for (n of needs(); track key(n)) {
            <li class="need" [attr.data-kind]="n.kind">
              <div class="row head">
                <span [class]="'badge ' + tone(n.kind)">{{ label(n.kind) }}</span>
                @if (showTeam() || elsewhere(n)) {
                  <span class="muted small team">{{ n.label }}</span>
                }
                <span class="spacer"></span>
                @if (n.since) {
                  <mc-time class="muted small" [ms]="n.since" />
                }
              </div>
              <strong class="title">{{ n.title }}</strong>
              @if (n.kind === 'outside') {
                <mc-linked-text class="small detail" [text]="n.detail" />
              } @else {
                <span class="small detail">{{ n.detail }}</span>
              }
              @if (failed()?.key === key(n)) {
                <span class="small error" role="alert">{{ failed()?.why }}</span>
              }
              <div class="row acts">
                @if (n.kind === 'outside') {
                  <button
                    class="btn small primary"
                    type="button"
                    name="done"
                    [title]="'You did it: the task goes on now, and not at its time' | t"
                    [disabled]="busy() || telling()"
                    (click)="done(n)"
                  >
                    {{ 'Done' | t }}
                  </button>
                }
                @if (elsewhere(n) || onCapacity(n) || n.kind === 'teamStopped') {
                  <a
                    class="btn small"
                    name="answer"
                    [routerLink]="link(n).path"
                    [queryParams]="link(n).query"
                    >{{ action(n) }}</a
                  >
                } @else {
                  <button
                    class="btn small"
                    type="button"
                    name="answer"
                    [disabled]="busy()"
                    (click)="act.emit(n)"
                  >
                    {{ action(n) }}
                  </button>
                  @if (n.kind === 'gate' && n.task === undefined) {
                    <button
                      class="btn small ghost"
                      type="button"
                      name="gate-to-lead"
                      [disabled]="busy()"
                      (click)="gateToLead.emit(n)"
                    >
                      {{ 'Give the gate to the lead' | t }}
                    </button>
                  }
                }
              </div>
            </li>
          }
        </ul>
      </section>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      h2 {
        display: flex;
        align-items: center;
        gap: 0.4rem;
      }
      ul {
        list-style: none;
        margin: 0 0 1rem;
        padding: 0;
        display: grid;
        gap: 0.5rem;
      }
      .need {
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
        min-width: 0;
        padding: 0.55rem 0.7rem;
        border: 1px solid var(--border);
        border-left: 3px solid var(--amber);
        border-radius: 0.5rem;
        background: var(--panel);
      }
      .head {
        gap: 0.4rem;
        flex-wrap: wrap;
      }
      .title,
      .detail,
      .team {
        overflow-wrap: anywhere;
      }
      .detail {
        color: var(--muted);
      }
      /* A gate's commands, each on a line of its own. */
      .title {
        white-space: pre-line;
      }
      .acts {
        gap: 0.4rem;
        flex-wrap: wrap;
        margin-top: 0.15rem;
      }
      /* Wider than a phone: what to do beside what it is. */
      @media (min-width: 768px) {
        .need {
          display: grid;
          grid-template-columns: minmax(0, 1fr) auto;
          column-gap: 1rem;
          row-gap: 0.2rem;
          align-items: center;
        }
        .head,
        .title,
        .detail {
          grid-column: 1;
        }
        /* Its age beside its kind, the button keeping the right. */
        .head .spacer {
          display: none;
        }
        .acts {
          grid-column: 2;
          grid-row: 1 / span 3;
          margin-top: 0;
          justify-content: flex-end;
        }
      }
    `,
  ],
})
export class TeamNeedsComponent {
  /** Oldest first, as the server lists them. */
  readonly needs = input.required<TeamNeedOf[]>();
  /** Each one names its team (the Teams page). */
  readonly showTeam = input(false);
  /** Each one is a link to where it is answered; else `act` asks the page. */
  readonly links = input(false);
  /** The team whose page this is: another one's need is a link to that
   * team's page (the needs of an application's teams together). */
  readonly here = input('');
  /** An action of the page's is under way. */
  readonly busy = input(false);
  /** Answer this one (the page opens its sheet, or does it). */
  readonly act = output<TeamNeedOf>();
  /** The gate goes back to the lead instead of being confirmed. */
  readonly gateToLead = output<TeamNeedOf>();

  private readonly api = inject(ApiService);
  /** A *Done* is on its way; what became of the last one, when it failed. */
  protected readonly telling = signal(false);
  protected readonly failed = signal<{ key: string; why: string } | null>(null);

  protected readonly key = needKey;
  protected readonly link = needLink;
  protected readonly onCapacity = needOnCapacity;

  /** What a task waited for elsewhere is done: its role looks at it now. */
  protected async done(n: TeamNeedOf): Promise<void> {
    if (n.task === undefined || this.telling()) return;
    this.telling.set(true);
    this.failed.set(null);
    try {
      await this.api.updateTeamTask(n.team, n.task, { later: 'now', toldAt: n.since });
    } catch (e) {
      this.failed.set({ key: needKey(n), why: describeError(e).text });
    } finally {
      this.telling.set(false);
    }
  }

  /** Answered on another page. */
  protected elsewhere(n: TeamNeedOf): boolean {
    return this.links() || (!!this.here() && n.team !== this.here());
  }

  protected label(kind: NeedKind): string {
    return tr(NEED_LABELS[kind] ?? kind);
  }

  protected tone(kind: NeedKind): string {
    return TONES[kind] ?? '';
  }

  /** The button's words: a gate that could not run opens its task, and
   * what only the team's page does is a link to it on the Teams page. */
  protected action(n: TeamNeedOf): string {
    if (n.kind === 'gate' && n.task !== undefined) return tr('Open the task');
    if (this.elsewhere(n) && (n.kind === 'roleFailed' || n.kind === 'gate')) {
      return tr('Open the team');
    }
    return tr(ACTIONS[n.kind] ?? 'Open');
  }
}
