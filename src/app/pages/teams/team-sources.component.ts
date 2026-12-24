import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { sessionLink } from '../../core/session-links';
import { TeamSource, TeamView, byChatGpt, sourceWords, sourcesCross } from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { SessionChoiceComponent } from './session-choice.component';

/**
 * The sessions a running team may ask (docs/TEAMS.md "Sessions a team may
 * ask"), each a link to it, and *Change…* to name others: that holds at
 * once.
 */
@Component({
  selector: 'mc-team-sources',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, RouterLink, SessionChoiceComponent, TPipe],
  template: `
    <div class="line small">
      <span class="muted">{{ 'May ask' | t }}</span>
      @for (s of team().sources ?? []; track s.session) {
        <a class="src" [routerLink]="link(s)" [attr.data-session]="s.session"
          ><mc-icon name="chat" [size]="12" /> {{ s.name }}
          @if (about(s); as more) {
            <span class="muted">{{ more }}</span>
          }
        </a>
      } @empty {
        <span class="muted">{{ 'no session of yours without asking you' | t }}</span>
      }
      @if (!editing()) {
        <button class="link" type="button" name="change-sources" (click)="edit()">
          {{ 'Change…' | t }}
        </button>
      }
    </div>
    @if (editing()) {
      <div class="card editor">
        <p class="small muted">
          {{
            'Its roles read what these sessions said and ask them when they need a fact, and you are not asked each time. The sessions stay as they are.'
              | t
          }}
          @switch (crosses()) {
            @case ('answers') {
              {{ 'What they answer reaches ChatGPT too, so it goes to OpenAI.' | t }}
            }
            @case ('questions') {
              {{ 'What a role asks a ChatGPT conversation goes to OpenAI.' | t }}
            }
          }
        </p>
        <mc-session-choice [(chosen)]="draft" [without]="roles()" />
        @if (error()) {
          <p class="notice error small" role="alert">{{ error() }}</p>
        }
        <div class="row">
          <span class="spacer"></span>
          <button class="btn small" type="button" [disabled]="busy()" (click)="editing.set(false)">
            {{ 'Cancel' | t }}
          </button>
          <button
            class="btn small primary"
            type="button"
            name="save-sources"
            [disabled]="busy()"
            (click)="save()"
          >
            {{ 'Save' | t }}
          </button>
        </div>
      </div>
    }
  `,
  styles: [
    `
      :host {
        display: block;
        margin: 0.4rem 0 0.8rem;
      }
      .line {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.25rem 0.7rem;
      }
      .src {
        overflow-wrap: anywhere;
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
      .editor {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
        margin-top: 0.5rem;
      }
      .editor p {
        margin: 0;
      }
    `,
  ],
})
export class TeamSourcesComponent {
  private readonly api = inject(ApiService);

  readonly team = input.required<TeamView>();
  readonly changed = output<TeamView>();

  protected readonly editing = signal(false);
  protected readonly draft = signal<TeamSource[]>([]);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly about = sourceWords;
  /** The team's own sessions are never asked. */
  protected readonly roles = computed(() =>
    this.team().roles.flatMap((r) => (r.sessionId ? [r.sessionId] : [])),
  );
  protected readonly crosses = computed(() =>
    sourcesCross(
      this.draft(),
      this.team().roles.some((r) => byChatGpt(r)),
    ),
  );

  protected link(s: TeamSource): string[] {
    return sessionLink(s.session, s.machine);
  }

  protected edit(): void {
    this.draft.set(this.team().sources ?? []);
    this.error.set('');
    this.editing.set(true);
  }

  protected async save(): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      this.changed.emit(await this.api.setTeamSources(this.team().id, this.draft()));
      this.editing.set(false);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
