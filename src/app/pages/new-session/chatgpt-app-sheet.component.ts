import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { ChatGptConversation } from '../../core/chatgpt';
import { FolderChoiceService, folderQuestionOf } from '../../core/folder-choice.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { sessionLink } from '../../core/session-links';
import { IconComponent } from '../../shared/icon.component';
import { SheetComponent } from '../../shared/sheet.component';
import { RelativeTimePipe } from '../../shared/time.pipes';
import { shortPath } from '../../shared/util';

/** After the last keystroke of a search. */
const SEARCH_MS = 300;

/**
 * *Go on with a conversation from the ChatGPT app* (docs/CHATGPT.md): the
 * app's conversations on this computer, the latest first, with a search.
 * Choosing one brings it into Mother Claude's list — it stays the same
 * conversation, in the app too — and opens it; one that is here already just
 * opens. One whose folder is not on this computer asks where it works here.
 */
@Component({
  selector: 'mc-chatgpt-app-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [FormsModule, IconComponent, RelativeTimePipe, SheetComponent, TPipe],
  template: `
    <mc-sheet
      [open]="open()"
      [title]="'Conversations in the ChatGPT app' | t"
      (closed)="closed.emit()"
    >
      <p class="muted small">
        {{
          'It stays the same conversation, in the ChatGPT app too. Only one of the two can write in it at a time.'
            | t
        }}
      </p>
      <input
        type="search"
        [placeholder]="'Search conversations' | t"
        [attr.aria-label]="'Search conversations' | t"
        [ngModel]="query()"
        (ngModelChange)="search($event)"
      />
      @if (error()) {
        <p class="notice error small" role="alert">{{ error() }}</p>
      }
      <ul class="list">
        @for (c of list(); track c.id) {
          <li>
            <button class="conv" type="button" [disabled]="!!opening()" (click)="choose(c)">
              <span class="main">
                <span class="cname">{{ c.name }}</span>
                <span class="cpath" [class.gone]="!c.folderHere">{{ short(c.cwd) }}</span>
              </span>
              @if (opening() === c.id) {
                <span class="spin" aria-hidden="true"></span>
              } @else if (c.here) {
                <span class="small here">{{ 'In your list' | t }}</span>
              } @else {
                <span class="small muted when">{{ c.updatedAt | relTime }}</span>
              }
              <mc-icon name="chevronRight" [size]="15" />
            </button>
          </li>
        } @empty {
          @if (!loading() && !error()) {
            <li class="muted small none">{{ 'No conversations found.' | t }}</li>
          }
        }
      </ul>
      @if (loading()) {
        <p class="muted small" role="status">{{ 'Loading…' | t }}</p>
      } @else if (next()) {
        <button class="btn small" type="button" (click)="more()">{{ 'Show more' | t }}</button>
      }
    </mc-sheet>
  `,
  styles: [
    `
      .list {
        list-style: none;
        margin: 0.6rem 0;
        padding: 0;
        display: grid;
        gap: 0.35rem;
      }
      .conv {
        appearance: none;
        display: flex;
        align-items: center;
        gap: 0.6rem;
        width: 100%;
        min-height: var(--tap);
        padding: 0.45rem 0.65rem;
        text-align: left;
        font: inherit;
        color: var(--text);
        background: var(--panel-2);
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        cursor: pointer;
      }
      .conv:hover:not(:disabled) {
        border-color: var(--border-strong);
      }
      .conv:disabled {
        cursor: default;
      }
      .conv mc-icon {
        color: var(--faint);
      }
      .main {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
      }
      .cname,
      .cpath {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .cname {
        font-weight: 500;
      }
      .cpath {
        font-family: var(--mono);
        font-size: 0.75rem;
        color: var(--muted);
      }
      .cpath.gone {
        color: var(--amber);
      }
      .here {
        color: var(--green);
        white-space: nowrap;
      }
      .when {
        white-space: nowrap;
      }
      .none {
        padding: 0.5rem 0;
      }
      .spin {
        width: 0.9rem;
        height: 0.9rem;
        border-radius: 50%;
        border: 2px solid var(--accent-text);
        border-right-color: transparent;
        animation: mc-spin 0.7s linear infinite;
      }
    `,
  ],
})
export class ChatGptAppSheetComponent {
  private api = inject(ApiService);
  private router = inject(Router);
  private folders = inject(FolderChoiceService);

  readonly open = input(false);
  readonly closed = output<void>();

  protected readonly query = signal('');
  protected readonly list = signal<ChatGptConversation[]>([]);
  protected readonly next = signal<string | undefined>(undefined);
  protected readonly loading = signal(false);
  protected readonly error = signal('');
  /** The one being brought in. */
  protected readonly opening = signal('');
  protected readonly short = shortPath;

  private asked = 0;
  private timer?: ReturnType<typeof setTimeout>;

  constructor() {
    effect(() => {
      if (!this.open()) return;
      untracked(() => {
        this.query.set('');
        void this.load();
      });
    });
    inject(DestroyRef).onDestroy(() => clearTimeout(this.timer));
  }

  protected search(q: string): void {
    this.query.set(q);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.load(), SEARCH_MS);
  }

  protected more(): void {
    void this.load(this.next());
  }

  /** A page (`after`: the one after what shows); a newer question wins. */
  private async load(after?: string): Promise<void> {
    const mine = ++this.asked;
    this.loading.set(true);
    this.error.set('');
    if (!after) {
      this.list.set([]);
      this.next.set(undefined);
    }
    try {
      const page = await this.api.getChatGptConversations(this.query(), after);
      if (mine !== this.asked) return;
      const known = new Set(this.list().map((c) => c.id));
      this.list.update((l) => [...l, ...page.conversations.filter((c) => !known.has(c.id))]);
      this.next.set(page.next);
    } catch (e) {
      if (mine === this.asked) this.error.set(describeError(e).text);
    } finally {
      if (mine === this.asked) this.loading.set(false);
    }
  }

  protected async choose(c: ChatGptConversation, folder?: string): Promise<void> {
    if (this.opening()) return;
    this.opening.set(c.id);
    this.error.set('');
    try {
      if (!c.here) await this.api.bringChatGptConversation(c.id, folder ? { folder } : {});
      this.closed.emit();
      await this.router.navigate(sessionLink(c.id, null));
    } catch (e) {
      const question = folder ? null : folderQuestionOf(e);
      this.opening.set('');
      if (!question) {
        this.error.set(describeError(e).text);
        return;
      }
      const chosen = await this.folders.ask(question);
      if (chosen) await this.choose(c, chosen);
      return;
    }
    this.opening.set('');
  }
}
