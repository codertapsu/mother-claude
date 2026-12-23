import { Component, effect, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { ApiService, describeError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { TeamRequest } from '../../core/team-links';
import { REQUEST_REASON_MAX, TeamView } from '../../core/teams';
import { SheetComponent } from '../../shared/sheet.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';

/**
 * A team the lead asks for (docs/TEAMS.md "A team the lead asks for"): its
 * part of the work, the template of yours it would start from, what it would
 * own, and why. Starting it — where it works, its account and its commands
 * are yours to choose there — is what grants it; declined, the lead hears
 * why.
 */
@Component({
  selector: 'mc-team-request-sheet',
  imports: [FormsModule, SheetComponent, TimeAgoComponent, TPipe],
  template: `
    <mc-sheet [open]="open()" [title]="'The lead asks for a team' | t" (closed)="closed.emit()">
      @if (request(); as q) {
        <div class="stack">
          <div class="row head">
            <strong class="name">{{ q.slot.title }}</strong>
            <span class="mono small muted">{{ q.slot.id }}</span>
            <span class="spacer"></span>
            <mc-time class="muted small" [ms]="q.createdAt" />
          </div>
          <section>
            <h4 class="field-label">{{ 'Why the work needs it' | t }}</h4>
            <p class="text">{{ q.why }}</p>
          </section>
          @if (q.slot.description) {
            <section>
              <h4 class="field-label">{{ 'Its part of the work' | t }}</h4>
              <p class="text">{{ q.slot.description }}</p>
            </section>
          }
          <ul class="facts small">
            <li>{{ 'It starts from the template {name}.' | t: { name: templateName(q) } }}</li>
            @if (q.slot.mount) {
              <li>
                {{
                  'It has a repository of its own, which belongs at {folder} in the whole.'
                    | t: { folder: q.slot.mount }
                }}
              </li>
            } @else {
              <li>{{ 'It works in a copy of this project.' | t }}</li>
            }
            @if (q.slot.owns?.length) {
              <li>{{ 'It would own {files}.' | t: { files: q.slot.owns!.join(', ') } }}</li>
            }
          </ul>
          <label class="field">
            <span class="field-label">{{ 'Why you decline it (optional)' | t }}</span>
            <textarea
              name="request-reason"
              rows="2"
              [attr.maxlength]="reasonMax"
              [ngModel]="reason()"
              (ngModelChange)="reason.set($event)"
            ></textarea>
            <span class="field-hint">{{
              'The lead hears your answer at once, or at its next start.' | t
            }}</span>
          </label>
          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          <div class="row">
            <span class="spacer"></span>
            <button
              class="btn"
              type="button"
              name="decline"
              [disabled]="busy()"
              (click)="decline()"
            >
              {{ 'Decline' | t }}
            </button>
            <button
              class="btn primary"
              type="button"
              name="start"
              [disabled]="busy()"
              (click)="start.emit(q)"
            >
              {{ 'Start this team…' | t }}
            </button>
          </div>
        </div>
      } @else {
        <p class="muted">{{ 'This request is no longer open: it was answered.' | t }}</p>
        <div class="row">
          <span class="spacer"></span>
          <button class="btn" type="button" (click)="closed.emit()">{{ 'Close' | t }}</button>
        </div>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .head {
        gap: 0.5rem;
        flex-wrap: wrap;
      }
      .name {
        overflow-wrap: anywhere;
      }
      h4 {
        margin: 0 0 0.2rem;
      }
      .text {
        margin: 0;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
      .facts {
        margin: 0;
        padding-left: 1.1rem;
        display: grid;
        gap: 0.15rem;
        color: var(--muted);
      }
      .facts li {
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class TeamRequestSheetComponent {
  private readonly api = inject(ApiService);

  readonly open = input(false);
  readonly team = input.required<TeamView>();
  /** The request; null once it is answered (here or elsewhere). */
  readonly request = input<TeamRequest | null>(null);
  readonly closed = output<void>();
  /** Declined: the team as it is now. */
  readonly answered = output<TeamView>();
  /** It is to be started: *Start a team* opens on it. */
  readonly start = output<TeamRequest>();

  protected readonly reason = signal('');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly reasonMax = REQUEST_REASON_MAX;

  constructor() {
    effect(() => {
      if (this.open()) {
        this.error.set('');
        this.reason.set('');
      }
    });
  }

  /** The template's name where this team's own template names it, else its
   * id. */
  protected templateName(q: TeamRequest): string {
    const named = this.team().teamSlots?.find((s) => s.template === q.slot.template);
    return named?.templateName ?? q.slot.template;
  }

  protected async decline(): Promise<void> {
    const q = this.request();
    if (!q || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const reason = this.reason().trim();
      this.answered.emit(await this.api.declineTeamRequest(this.team().id, q.id, reason));
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
