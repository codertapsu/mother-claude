import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router, RouterLink } from '@angular/router';

import { ApiService, errorMessage } from '../../core/api.service';
import { goesToClaude, isChatGpt } from '../../core/chatgpt';
import { ChatGptPlacesService } from '../../core/chatgpt-places.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineScopes } from '../../core/machine-scope';
import { SessionSummary } from '../../core/models';
import { RealtimeService } from '../../core/realtime.service';
import { RemoteSessionsService } from '../../core/remote-sessions.service';
import { planFill, usedUpNotice } from '../../core/resources';
import { sessionLink } from '../../core/session-links';
import { EmptyStateComponent } from '../../shared/empty-state.component';
import { IconComponent } from '../../shared/icon.component';
import { PageHeadComponent } from '../../shared/page-head.component';
import { SessionCardComponent } from '../../shared/session-card.component';
import { ChatGptCardComponent } from '../accounts/chatgpt-card.component';

/** How many conversations show at first. */
const SHOWN = 20;

/**
 * *ChatGPT* (docs/CHATGPT.md): say what you want and the conversation
 * starts — on this computer, or on the one that has ChatGPT, about no
 * project. *Choose a project…* takes the words along to New session, where
 * the project, the model, the computer and pictures are picked. Below, the
 * conversations there are, on every computer. Without a ChatGPT to use:
 * what it takes to have one.
 */
@Component({
  selector: 'mc-chatgpt-page',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    ChatGptCardComponent,
    EmptyStateComponent,
    FormsModule,
    IconComponent,
    PageHeadComponent,
    RouterLink,
    SessionCardComponent,
    TPipe,
  ],
  template: `
    <div class="page narrow">
      <mc-page-head
        heading="ChatGPT"
        [lede]="
          'Writing, pictures, a second opinion. It can ask your Claude sessions for what it needs to know.'
            | t
        "
        help="chatgpt"
      />
      @if (place(); as p) {
        <form class="card" (ngSubmit)="start()">
          <label class="field">
            <span class="field-label">{{ 'New conversation' | t }}</span>
            <textarea
              name="words"
              rows="4"
              [ngModel]="words()"
              (ngModelChange)="words.set($event)"
              (keydown)="onKey($event)"
              [placeholder]="'What do you want ChatGPT to do?' | t"
            ></textarea>
          </label>
          <p class="muted small on">{{ on() }}</p>
          @if (usedUp(); as words) {
            <p class="notice warn small">{{ words }}</p>
          }
          @if (error()) {
            <p class="notice error" role="alert">{{ error() }}</p>
          }
          <div class="actions">
            <button
              class="btn primary"
              type="submit"
              [disabled]="starting() || !words().trim() || (p.usedUp && !claude())"
            >
              <mc-icon name="send" [size]="16" />
              {{ starting() ? ('Starting…' | t) : ('Start' | t) }}
            </button>
            <a
              class="btn ghost"
              routerLink="/new"
              [queryParams]="{ assistant: 'chatgpt' }"
              [state]="{ words: words() }"
            >
              {{ 'Choose a project, model or pictures…' | t }}
            </a>
          </div>
        </form>
      } @else {
        <mc-chatgpt-card />
      }

      <h2>{{ 'Conversations' | t }}</h2>
      <div class="cards">
        @for (s of shown(); track s.id) {
          <mc-session-card [session]="s" [machine]="remote.tagOf(s)" />
        } @empty {
          <mc-empty-state icon="chat" [heading]="'No conversations yet' | t" />
        }
      </div>
      @if (all().length > shown().length) {
        <button class="btn ghost more" type="button" (click)="many.set(true)">
          {{ 'Show all {n}' | t: { n: all().length } }}
        </button>
      }
    </div>
  `,
  styles: `
    form.card {
      display: flex;
      flex-direction: column;
      gap: 0.6rem;
      margin-bottom: 1rem;
    }
    .on {
      margin: 0;
    }
    .actions {
      display: flex;
      flex-wrap: wrap;
      gap: 0.5rem;
    }
    .cards {
      display: grid;
      gap: 0.6rem;
    }
    .more {
      margin-top: 0.75rem;
    }
    @media (max-width: 767px) {
      .actions .btn {
        width: 100%;
      }
    }
  `,
})
export class ChatGptPageComponent {
  private readonly api = inject(ApiService);
  private readonly router = inject(Router);
  private readonly scopes = inject(MachineScopes);
  private readonly places = inject(ChatGptPlacesService);
  private readonly realtime = inject(RealtimeService);
  protected readonly remote = inject(RemoteSessionsService);

  /** The computer whose ChatGPT the conversation starts with. */
  protected readonly place = this.places.best;
  protected readonly on = computed(() => {
    const p = this.place();
    if (!p) return '';
    const plan = p.plan ? tr('ChatGPT {plan}', { plan: p.plan }) : '';
    return [tr('On {name}', { name: p.name }), plan, planFill(p.windows)]
      .filter(Boolean)
      .join(' · ');
  });
  /** Claude goes on with what starts there now. */
  protected readonly claude = computed(() => goesToClaude(this.places.at(this.place()).view()));
  protected readonly usedUp = computed(() => {
    const p = this.place();
    return p ? usedUpNotice(p, this.claude()) : '';
  });
  protected readonly words = signal('');
  protected readonly starting = signal(false);
  protected readonly error = signal('');

  /** Every ChatGPT conversation, the last one first. */
  protected readonly all = computed<SessionSummary[]>(() =>
    [...this.realtime.sessions(), ...this.remote.sessions()]
      .filter((s) => isChatGpt(s))
      .sort((a, b) => (b.lastActivityAt ?? 0) - (a.lastActivityAt ?? 0)),
  );
  protected readonly many = signal(false);
  protected readonly shown = computed(() =>
    this.many() ? this.all() : this.all().slice(0, SHOWN),
  );

  constructor() {
    this.places.follow();
    // (Whether Claude goes on in its place, its own computer says.)
    effect(() => {
      const p = this.place();
      if (p?.machine && p.usedUp) untracked(() => this.places.at(p).ensureLoaded());
    });
  }

  /** ⌘↩ or Ctrl+↩ starts it; ↩ alone is a new line. */
  protected onKey(e: KeyboardEvent): void {
    if (e.key !== 'Enter' || !(e.metaKey || e.ctrlKey) || e.isComposing) return;
    e.preventDefault();
    void this.start();
  }

  protected async start(): Promise<void> {
    const place = this.place();
    const prompt = this.words().trim();
    if (!place || !prompt || this.starting()) return;
    this.starting.set(true);
    this.error.set('');
    const { machine } = place;
    try {
      const api = machine ? this.scopes.api(machine) : this.api;
      // About no project: in that computer's folder for those.
      const { id } = await api.spawnSession({ cwd: '', prompt, assistant: 'chatgpt' });
      this.words.set('');
      void this.router.navigate(sessionLink(id, machine));
    } catch (e) {
      this.error.set(tr('Could not start the conversation: {error}', { error: errorMessage(e) }));
    } finally {
      this.starting.set(false);
    }
  }
}
