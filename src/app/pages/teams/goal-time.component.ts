import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { GoalTime, TimeParts } from '../../core/teams';
import { formatCountdown } from '../../shared/util';

/** A row of tasks shorter than this holds nobody up worth saying. */
const ROW_SHOWN = 3;

interface PartLine {
  key: keyof TimeParts;
  name: string;
  /** What it means, for the pointer. */
  says: string;
  ms: number;
  /** Of the longest part, for its bar. */
  share: number;
}

/**
 * Where a goal's time went (docs/TEAMS.md "Where the time goes"): what its
 * tasks were in, the longest part first, each with its bar and its time —
 * and the longest row of tasks that build on one another, with how long what
 * is left of it takes at the pace so far.
 */
@Component({
  selector: 'mc-goal-time',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    @if (parts().length) {
      <div class="field-label">{{ 'Where the time went' | t }}</div>
      <ul class="parts small">
        @for (p of parts(); track p.key) {
          <li [attr.data-part]="p.key" [title]="p.says">
            <span class="name">{{ p.name }}</span>
            <span class="bar" aria-hidden="true"
              ><span class="fill" [style.width.%]="p.share"></span
            ></span>
            <span class="ms">{{ took(p.ms) }}</span>
          </li>
        }
      </ul>
      <p class="faint small">
        {{
          'All its tasks together. Tasks run side by side, so this adds up to more than the time that passed.'
            | t
        }}
      </p>
    }
    @if (row(); as r) {
      <p class="small row">{{ r }}</p>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
      }
      .parts {
        display: grid;
        grid-template-columns: max-content 1fr max-content;
        gap: 0.3rem 0.6rem;
        margin: 0;
        padding: 0;
        list-style: none;
      }
      li {
        display: grid;
        grid-column: 1 / -1;
        grid-template-columns: subgrid;
        align-items: center;
      }
      .bar {
        display: block;
        height: 0.6rem;
        min-width: 3rem;
      }
      .fill {
        display: block;
        height: 100%;
        min-width: 2px;
        border-radius: 0 4px 4px 0;
        background: var(--accent);
      }
      .ms {
        text-align: right;
        font-variant-numeric: tabular-nums;
      }
      p {
        margin: 0;
      }
      @media (max-width: 30rem) {
        .parts {
          grid-template-columns: 1fr max-content;
        }
        .bar {
          grid-row: 2;
          grid-column: 1 / -1;
        }
      }
    `,
  ],
})
export class GoalTimeComponent {
  readonly time = input.required<GoalTime>();
  /** The titles of the team's roles, by id. */
  readonly roles = input<Record<string, string>>({});

  protected readonly took = formatCountdown;

  protected readonly parts = computed<PartLine[]>(() => {
    const p = this.time().parts;
    const names: Record<keyof TimeParts, [string, string]> = {
      workMs: [tr('Doing the work'), tr('A role works on a task for the first time.')],
      fixesMs: [
        tr('Doing it again'),
        tr('A review or a check sent a task back, and its role changes it.'),
      ],
      reviewMs: [tr('Being reviewed'), tr('A reviewer reads a finished task.')],
      reviewWaitMs: [
        tr('Waiting for a reviewer'),
        tr('A finished task waits until its reviewer is free.'),
      ],
      checksMs: [tr('Being checked'), tr('Mother Claude runs its checks, or they wait.')],
      leadMs: [tr('Waiting for the lead'), tr('For its verdict, or its answer to a question.')],
      youMs: [tr('Waiting for you'), tr('For your verdict, or your answer to a question.')],
      queueMs: [
        tr('Waiting for its role'),
        tr('A task could start, but its role is busy or waits for room.'),
      ],
      asideMs: [
        tr('Set aside'),
        tr('Its role waits for something outside of the team, until a time it chose.'),
      ],
    };
    const most = Math.max(...Object.values(p), 1);
    return (Object.keys(names) as (keyof TimeParts)[])
      .map((key) => ({
        key,
        name: names[key][0],
        says: names[key][1],
        ms: p[key] ?? 0,
        share: (100 * (p[key] ?? 0)) / most,
      }))
      .filter((l) => l.ms >= 60_000)
      .sort((a, b) => b.ms - a.ms);
  });

  protected readonly row = computed(() => {
    const r = this.time().row;
    if (!r || r.tasks.length < ROW_SHOWN) return '';
    const n = r.tasks.length;
    const whose = r.role
      ? tr('{n} of its tasks run one after the other, all for {role}: {tasks}.', {
          n,
          role: this.roles()[r.role] ?? r.role,
          tasks: numbered(r.tasks),
        })
      : tr('{n} of its tasks run one after the other: {tasks}.', { n, tasks: numbered(r.tasks) });
    if (!r.left) return whose;
    const why = tr(
      'Each waits until the one before it is reviewed and merged, so this row decides how soon the goal can be done.',
    );
    const left = r.leftMs
      ? tr('{n} of them are left: about {time} at the pace so far.', {
          n: r.left,
          time: formatCountdown(r.leftMs),
        })
      : tr('{n} of them are left.', { n: r.left });
    return `${whose} ${why} ${left}`;
  });
}

function numbered(tasks: number[]): string {
  return tasks.map((t) => `#${t}`).join(' → ');
}
