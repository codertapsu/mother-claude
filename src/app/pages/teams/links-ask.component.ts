import { Component, computed, input } from '@angular/core';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { LinkedEnd, LinksAsk, linkedOutcome, linkedWords } from '../../core/team-links';

const HEADINGS: Readonly<Record<LinkedEnd, string>> = {
  stop: 'Another team is linked to this one',
  remove: 'Another team is linked to this one',
  task: 'Another team works on this task',
  goal: 'Another team is linked to this goal',
};

const BUTTONS: Readonly<Record<LinkedEnd, string>> = {
  stop: 'Stop the team',
  remove: 'Remove the team',
  task: 'Cancel the task',
  goal: 'Cancel the goal',
};

/**
 * What a stop, a removal or a cancel asks first when another team waits for
 * what ends, or works on it (`LinksAsk`, `409 confirm_links`): each of them,
 * and what becomes of them.
 */
@Component({
  selector: 'mc-links-ask',
  imports: [TPipe],
  template: `
    @if (ask().links(); as links) {
      <div class="notice warn" role="alert">
        <strong>{{ heading() }}</strong>
        <ul class="small">
          @for (l of links; track $index) {
            <li>{{ words(l) }}</li>
          }
        </ul>
        <p class="small">{{ outcome() }}</p>
        <div class="acts">
          <span class="spacer"></span>
          <button class="btn ghost small" type="button" (click)="ask().clear()">
            {{ 'Go back' | t }}
          </button>
          <button
            class="btn danger small"
            type="button"
            name="confirm-links"
            [disabled]="busy()"
            (click)="ask().confirm()"
          >
            {{ button() }}
          </button>
        </div>
      </div>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      ul {
        margin: 0.3rem 0;
        padding-left: 1.1rem;
      }
      li {
        overflow-wrap: anywhere;
      }
      p {
        margin: 0;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.5rem;
        margin-top: 0.5rem;
      }
      .spacer {
        flex: 1;
      }
    `,
  ],
})
export class LinksAskComponent {
  readonly ask = input.required<LinksAsk>();
  readonly busy = input(false);

  protected readonly words = linkedWords;
  protected readonly heading = computed(() => tr(HEADINGS[this.ask().end()]));
  protected readonly button = computed(() => tr(BUTTONS[this.ask().end()]));
  protected readonly outcome = computed(() =>
    linkedOutcome(this.ask().end(), this.ask().links() ?? []),
  );
}
