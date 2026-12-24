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
import { computerNoun } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachinesService } from '../../core/machines.service';
import { TeamView } from '../../core/teams';

/**
 * Where a running team's workers run (docs/TEAMS.md "Where a role runs"): on
 * this computer, or each where there is room — which holds for the ones that
 * have not started yet, as a role stays where its conversation is. Shown
 * once another computer is paired.
 */
@Component({
  selector: 'mc-team-spread',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    @if (shown()) {
      <div class="line small">
        <span class="muted">{{ 'Its workers run' | t }}</span>
        <span>{{
          team().spread
            ? ('where there is room as each first starts' | t)
            : ('on this {computer}, unless a role names another' | t: { computer: computer() })
        }}</span>
        <button class="link" type="button" name="spread" [disabled]="busy()" (click)="toggle()">
          {{ team().spread ? ('Keep them here' | t) : ('Spread them over your computers' | t) }}
        </button>
      </div>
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
    `,
  ],
})
export class TeamSpreadComponent {
  private api = inject(ApiService);
  private machines = inject(MachinesService);

  readonly team = input.required<TeamView>();
  readonly changed = output<TeamView>();

  protected readonly computer = computerNoun;
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly shown = computed(() => {
    const v = this.machines.view();
    return !!this.team().spread || (!!v?.enabled && v.peers.length > 0);
  });

  protected async toggle(): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.setTeamSpread(this.team().id, !this.team().spread));
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
