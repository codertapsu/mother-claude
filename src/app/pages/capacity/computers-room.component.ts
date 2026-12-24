import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  input,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { CapacityView } from '../../core/capacity';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { ComputerResources, roomLine } from '../../core/resources';
import { ResourcesService } from '../../core/resources.service';

/**
 * How much room each of the person's computers has now, and what this
 * computer's teams run on it (docs/MACHINES.md "Where there is room"): what
 * Mother Claude goes by when it chooses one. Nothing while no other
 * computer is paired.
 */
@Component({
  selector: 'mc-computers-room',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [RouterLink, TPipe],
  template: `
    @if (rows().length > 1) {
      <h2>{{ 'Room on each computer' | t }}</h2>
      <p class="muted small">
        {{ 'Work for any of your computers goes where there is most room as it starts.' | t }}
        <a routerLink="/computers">{{ 'What each one has' | t }}</a>
      </p>
      <ul class="card list">
        @for (c of rows(); track c.machine) {
          <li class="entry" [attr.data-computer]="c.machine || 'here'">
            <div class="row">
              <strong>{{ c.name }}</strong>
              @if (c.places !== undefined) {
                <span class="badge" [class.accent]="c.places > 0">{{ c.placesWords }}</span>
              }
              <span class="spacer"></span>
              <span class="muted small">{{ c.runs }}</span>
            </div>
            <p class="muted small line">{{ c.line }}</p>
          </li>
        }
      </ul>
    }
  `,
  styles: [
    `
      ul.list {
        margin: 0;
        padding-top: 0;
        padding-bottom: 0;
        list-style: none;
      }
      .entry {
        padding: 0.65rem 0;
      }
      .row {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.25rem 0.6rem;
      }
      .spacer {
        flex: 1;
      }
      .line {
        margin: 0.2rem 0 0;
      }
    `,
  ],
})
export class ComputersRoomComponent {
  private readonly resources = inject(ResourcesService);

  readonly view = input.required<CapacityView>();

  protected readonly rows = computed(() => {
    const all = this.resources.view();
    if (!all) return [];
    return [
      this.row(all.here, '', this.view().running.length),
      ...all.machines.map((m) =>
        this.row(
          m,
          m.machine,
          (this.view().remoteRoles ?? []).filter((r) => r.machine === m.machine && r.alive).length,
        ),
      ),
    ];
  });

  constructor() {
    inject(DestroyRef).onDestroy(this.resources.watch());
  }

  private row(c: ComputerResources, machine: string, roles: number) {
    const has = c.silent ? undefined : c.has;
    const places = has ? (has.room.places ?? has.room.fits) : undefined;
    return {
      machine,
      name: c.name,
      places,
      placesWords:
        places === undefined
          ? ''
          : places === 0
            ? tr('no room for another role now')
            : places === 1
              ? tr('room for 1 more role')
              : tr('room for {n} more roles', { n: places }),
      runs:
        roles === 0
          ? tr('no role of your teams')
          : roles === 1
            ? tr('1 role of your teams')
            : tr('{n} roles of your teams', { n: roles }),
      line: has ? roomLine(has) : tr('It says nothing now.'),
    };
  }
}
