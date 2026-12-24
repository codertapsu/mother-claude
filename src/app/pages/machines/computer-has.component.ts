import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  input,
} from '@angular/core';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { chatGptThere, planFill, programText, roomLine } from '../../core/resources';
import { ResourcesService } from '../../core/resources.service';
import { RelativeTimePipe } from '../../shared/time.pipes';

/**
 * What a computer has (docs/MACHINES.md "What each computer has"): how much
 * of its memory, processors and disk is free now, and behind *What it has*
 * its sessions, ChatGPT, how full its Claude plans are and the programs on
 * it. Of a computer that is off, what it said last and when.
 */
@Component({
  selector: 'mc-computer-has',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [RelativeTimePipe, TPipe],
  template: `
    @if (computer()?.has; as h) {
      @if (room(); as line) {
        <p class="small room">
          {{ line }}
          @if (computer()?.silent && computer()?.heardAt; as at) {
            <span class="muted">· {{ 'as of {time}' | t: { time: (at | relTime) } }}</span>
          }
        </p>
      }
      <details>
        <summary class="small">{{ 'What it has' | t }}</summary>
        <dl class="small">
          <dt>{{ 'Sessions' | t }}</dt>
          <dd>{{ sessions() }}</dd>
          <dt>ChatGPT</dt>
          <dd>{{ chatGpt() }}</dd>
          @for (c of h.claude; track c.account) {
            <dt>{{ 'Claude ({account})' | t: { account: c.account } }}</dt>
            <dd>{{ fill(c.windows) || ('not known now' | t) }}</dd>
          }
          <dt>{{ 'Programs' | t }}</dt>
          <dd>
            @if (!h.programs) {
              <span class="muted">{{ 'Being looked for…' | t }}</span>
            } @else if (!h.programs.length) {
              <span class="muted">{{ 'None of those Mother Claude looks for.' | t }}</span>
            } @else {
              <ul class="programs">
                @for (p of h.programs; track p.name) {
                  <li [class.off]="p.running === false">{{ text(p) }}</li>
                }
              </ul>
            }
          </dd>
        </dl>
      </details>
    }
  `,
  styles: `
    .room {
      margin: 0.35rem 0;
    }
    summary {
      cursor: pointer;
      color: var(--muted);
    }
    dl {
      display: grid;
      grid-template-columns: max-content 1fr;
      gap: 0.35rem 0.9rem;
      margin: 0.5rem 0 0.2rem;
    }
    dt {
      color: var(--muted);
    }
    dd {
      margin: 0;
      min-width: 0;
      overflow-wrap: anywhere;
    }
    .programs {
      display: flex;
      flex-wrap: wrap;
      gap: 0.3rem 0.4rem;
      list-style: none;
      margin: 0;
      padding: 0;
    }
    .programs li {
      padding: 0.05rem 0.45rem;
      border: 1px solid var(--border);
      border-radius: 999px;
    }
    .programs li.off {
      color: var(--muted);
      border-style: dashed;
    }
    @media (max-width: 34rem) {
      dl {
        grid-template-columns: 1fr;
        gap: 0.1rem;
      }
      dd {
        margin-bottom: 0.4rem;
      }
    }
  `,
})
export class ComputerHasComponent {
  private readonly resources = inject(ResourcesService);

  /** A paired computer's id; none: this one. */
  readonly machine = input<string>();

  protected readonly computer = computed(() => this.resources.of(this.machine()));
  protected readonly room = computed(() => {
    const has = this.computer()?.has;
    return has ? roomLine(has) : '';
  });
  protected readonly sessions = computed(() => {
    const room = this.computer()?.has?.room;
    if (!room) return '';
    const open = tr('{n} open, {m} working', { n: room.sessions, m: room.working });
    return room.fits === undefined
      ? open
      : `${open} · ${tr('room for {n} more of a team', { n: room.fits })}`;
  });
  protected readonly chatGpt = computed(() => {
    const c = this.computer()?.has?.chatgpt;
    if (!c) return '';
    const plan = c.plan ? c.plan[0].toUpperCase() + c.plan.slice(1) : '';
    return [chatGptThere(c.state), plan, planFill(c.windows)].filter(Boolean).join(' · ');
  });
  protected readonly fill = planFill;
  protected readonly text = programText;

  constructor() {
    inject(DestroyRef).onDestroy(this.resources.watch());
  }
}
