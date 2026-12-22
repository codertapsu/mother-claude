import { Component, input, output, signal } from '@angular/core';

import { TPipe } from '../../core/i18n/t.pipe';
import { ChecksAsk } from '../../core/team-checks';
import { GateConfirmComponent } from './gate-confirm.component';

/**
 * What a start, a resume or a change of a team's settings asks about its
 * checks before it happens (`ChecksAsk`): on which computer one runs, where
 * several of yours are what it names, then whether you trust its commands.
 * Each answer sends the request again.
 */
@Component({
  selector: 'mc-checks-ask',
  imports: [GateConfirmComponent, TPipe],
  template: `
    @if (ask().computer(); as c) {
      <fieldset class="notice small choose" [attr.data-check]="c.check">
        <legend class="visually-hidden">{{ 'Which computer runs it' | t }}</legend>
        <p>{{ c.message }}</p>
        @for (m of c.computers; track m.id) {
          <label class="pick">
            <input
              type="radio"
              name="check-computer"
              [value]="m.id"
              [checked]="picked() === m.id"
              (change)="picked.set(m.id)"
            />
            <span>{{ m.name }}</span>
            @if (!m.online) {
              <span class="muted">{{ 'off now: its checks wait for it' | t }}</span>
            }
          </label>
        }
      </fieldset>
      <div class="acts">
        <span class="spacer"></span>
        <button class="btn ghost" type="button" [disabled]="busy()" (click)="cancel()">
          {{ 'Cancel' | t }}
        </button>
        <button
          class="btn primary"
          type="button"
          name="choose-computer"
          [disabled]="busy() || !chosen(c.computers)"
          (click)="choose()"
        >
          {{ 'Use this computer' | t }}
        </button>
      </div>
    } @else if (ask().command(); as c) {
      <mc-gate-confirm
        [command]="c"
        [label]="label()"
        [busy]="busy()"
        (confirmed)="answered.emit($event)"
        (cancelled)="cancel()"
      />
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .choose {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        margin: 0;
        min-width: 0;
      }
      p {
        margin: 0;
      }
      .pick {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.2rem 0.45rem;
        padding: 0.25rem 0;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.5rem;
        margin-top: 0.5rem;
      }
      .spacer {
        flex: 1;
      }
    `,
  ],
})
export class ChecksAskComponent {
  readonly ask = input.required<ChecksAsk>();
  /** What confirming the commands does ("Run it and start the team"). */
  readonly label = input.required<string>();
  readonly busy = input(false);
  /** Answered: send the request again, with the SHA-256 the person
   * confirmed when it was that question. */
  readonly answered = output<string | undefined>();

  protected readonly picked = signal('');

  /** One of the computers offered now is picked. */
  protected chosen(of: readonly { id: string }[]): boolean {
    return of.some((c) => c.id === this.picked());
  }

  protected choose(): void {
    this.ask().choose(this.picked());
    this.picked.set('');
    this.answered.emit(undefined);
  }

  protected cancel(): void {
    this.picked.set('');
    this.ask().clear();
  }
}
