import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { computerNoun } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { neverRisk } from '../../core/permission-rules';
import { TeamView, byChatGpt } from '../../core/teams';

/**
 * Whether a running team's roles that run in Bypass permissions are asked what
 * Claude Code still asks there (docs/PERMISSIONS.md "Never ask"): shown once a
 * role runs so. *Never ask me…* says the risk first and needs the dangerous
 * right; *Ask me again* holds at once.
 */
@Component({
  selector: 'mc-team-unasked',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    @if (shown()) {
      <div class="line small">
        <span class="muted">{{ 'Bypass permissions' | t }}</span>
        <span>{{
          team().unasked
            ? ('you are never asked, not even about dangerous actions' | t)
            : ('you are still asked about the few risky commands Claude Code stops at' | t)
        }}</span>
        @if (team().unasked) {
          <button
            class="link"
            type="button"
            name="ask-again"
            [disabled]="busy()"
            (click)="set(false)"
          >
            {{ 'Ask me again' | t }}
          </button>
        } @else if (!asking()) {
          <button class="link" type="button" name="never-ask" (click)="asking.set(true)">
            {{ 'Never ask me…' | t }}
          </button>
        }
      </div>
      @if (asking() && !team().unasked) {
        <div class="notice warn small ask">
          <span>
            {{ risk() }}
            {{ 'What touches Mother Claude’s own data always asks.' | t }}
            @if (!auth.canDangerous()) {
              {{
                'Only your {computer}, or a device allowed dangerous actions, can turn it on.'
                  | t: { computer: computer() }
              }}
            }
          </span>
          <div class="row">
            <button
              class="btn small danger"
              type="button"
              name="never-ask-yes"
              [disabled]="busy() || !auth.canDangerous()"
              (click)="set(true)"
            >
              {{ 'Never ask me' | t }}
            </button>
            <button class="btn small ghost" type="button" (click)="asking.set(false)">
              {{ 'Cancel' | t }}
            </button>
          </div>
        </div>
      }
      @if (error()) {
        <p class="notice error small" role="alert">{{ error() }}</p>
      }
    }
  `,
  styles: [
    `
      .line {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.2rem 0.5rem;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: var(--accent-text);
        font: inherit;
        text-align: left;
        cursor: pointer;
      }
      .link:hover {
        text-decoration: underline;
      }
      .ask {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        margin: 0.35rem 0 0;
      }
      .row {
        display: flex;
        flex-wrap: wrap;
        gap: 0.4rem;
      }
    `,
  ],
})
export class TeamUnaskedComponent {
  private api = inject(ApiService);
  protected readonly auth = inject(AuthService);

  readonly team = input.required<TeamView>();
  readonly changed = output<TeamView>();

  protected readonly computer = computerNoun;
  protected readonly risk = computed(neverRisk);
  /** *Never ask me…* was pressed: its risk is read first. */
  protected readonly asking = signal(false);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  /** A role Claude runs is in Bypass permissions, or was as this was chosen. */
  protected readonly shown = computed(() => {
    const t = this.team();
    const free = (r: TeamView['roles'][number]) =>
      r.permissionMode === 'bypassPermissions' && !byChatGpt(r);
    return !!t.unasked || t.roles.some(free);
  });

  protected async set(unasked: boolean): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.setTeamUnasked(this.team().id, unasked));
      this.asking.set(false);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
