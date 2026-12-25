import { ChangeDetectionStrategy, Component, inject, input, output, signal } from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { TeamView } from '../../core/teams';

/**
 * How careful a running team is (docs/TEAMS.md "A first version soon"): with
 * its usual care, or for a first version soon. Its roles that run hear a
 * change at once.
 */
@Component({
  selector: 'mc-team-quick',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    <div class="line small">
      <span class="muted">{{ 'It works' | t }}</span>
      <span>{{
        team().quick
          ? ('for a first version soon: the whole is reviewed once at the end, at high effort at most'
            | t)
          : ('with its usual care: each finished task goes through its reviews' | t)
      }}</span>
      <button class="link" type="button" name="quick" [disabled]="busy()" (click)="toggle()">
        {{ team().quick ? ('Its usual care again' | t) : ('Aim for a first version soon' | t) }}
      </button>
    </div>
    @if (error()) {
      <p class="notice error small" role="alert">{{ error() }}</p>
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
export class TeamQuickComponent {
  private api = inject(ApiService);

  readonly team = input.required<TeamView>();
  readonly changed = output<TeamView>();

  protected readonly busy = signal(false);
  protected readonly error = signal('');

  protected async toggle(): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.setTeamQuick(this.team().id, !this.team().quick));
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
