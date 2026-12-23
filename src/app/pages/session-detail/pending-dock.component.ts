import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  linkedSignal,
  untracked,
} from '@angular/core';

import { TPipe } from '../../core/i18n/t.pipe';
import { PendingRef } from '../../core/models';
import { ViewportService } from '../../core/viewport.service';
import { IconComponent } from '../../shared/icon.component';
import { lingerList } from '../../shared/linger';
import { PendingCardComponent } from '../../shared/pending-card.component';
import { SessionContext } from './session-context';

/**
 * The session's pending requests, pinned above the composer: one card at a
 * time with a "1 of N" pager (J/K on a focused card moves too), the card body
 * capped with its own scroll (lower for plans, whose full text is in the
 * transcript and the full-screen sheet, so the approve buttons stay in
 * view). While the composer has focus on a phone it folds into a one-line
 * "Claude needs you · Review" bar so the conversation stays visible above
 * the keyboard.
 */
@Component({
  selector: 'mc-pending-dock',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, PendingCardComponent, TPipe],
  template: `
    @if (list().length) {
      @if (collapsed()) {
        <button class="needs" type="button" (click)="expand()">
          <mc-icon name="hand" [size]="16" />
          <span>{{ '{assistant} needs you' | t: { assistant: ctx.assistant() } }}</span>
          <span class="spacer"></span>
          <span class="review">{{
            list().length > 1 ? ('Review ({n})' | t: { n: list().length }) : ('Review' | t)
          }}</span>
        </button>
      } @else {
        @if (list().length > 1) {
          <div class="pager" role="group" [attr.aria-label]="'Pending requests' | t">
            <button
              class="btn ghost small icon-only"
              type="button"
              [attr.aria-label]="'Previous request' | t"
              [disabled]="index() === 0"
              (click)="step(-1)"
            >
              <mc-icon name="back" [size]="16" />
            </button>
            <span class="count">{{ '{i} of {n}' | t: { i: index() + 1, n: list().length } }}</span>
            <button
              class="btn ghost small icon-only"
              type="button"
              [attr.aria-label]="'Next request' | t"
              [disabled]="index() >= list().length - 1"
              (click)="step(1)"
            >
              <mc-icon name="chevronRight" [size]="16" />
            </button>
          </div>
        }
        @if (current(); as c) {
          <mc-pending-card
            [item]="c.item"
            [session]="ctx.session()"
            [gone]="c.gone"
            [bodyMax]="c.item.kind === 'plan' ? 'min(22vh, 10rem)' : 'min(40vh, 20rem)'"
            (move)="step($event)"
            (sendAsMessage)="toComposer($event)"
          />
        }
      }
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
        min-width: 0;
        /* The composer below must stay on screen: the requests scroll. */
        max-height: calc(var(--vvh, 100dvh) * 0.52);
        overflow-y: auto;
        overscroll-behavior: contain;
      }
      :host:empty {
        display: none;
      }
      .needs {
        appearance: none;
        display: flex;
        align-items: center;
        gap: 0.5rem;
        min-height: var(--tap);
        padding: 0 0.85rem;
        border-radius: var(--radius);
        border: 1px solid var(--amber-border);
        background: var(--amber-soft);
        color: var(--text);
        font: inherit;
        font-size: 0.875rem;
        font-weight: 600;
        cursor: pointer;
      }
      .needs mc-icon,
      .review {
        color: var(--amber);
      }
      .pager {
        display: flex;
        align-items: center;
        justify-content: center;
        gap: 0.5rem;
        font-size: 0.8rem;
        color: var(--muted);
      }
      .count {
        font-variant-numeric: tabular-nums;
      }
    `,
  ],
})
export class PendingDockComponent {
  protected readonly ctx = inject(SessionContext);
  private viewport = inject(ViewportService);

  private readonly lingering = lingerList<PendingRef>(() => this.ctx.pending());
  /** This session's requests: another one opened in the same page (beside
   * the list, docs/UI-REDESIGN.md §9) leaves the last one's behind, never
   * as "answered elsewhere". */
  protected readonly list = computed(() => {
    const id = this.ctx.id();
    return this.lingering()
      .filter((p) => p.item.sessionId === id)
      .sort((a, b) => a.item.createdAt - b.item.createdAt);
  });
  protected readonly index = linkedSignal<number, number>({
    source: () => this.list().length,
    computation: (len, prev) => Math.max(0, Math.min(prev?.value ?? 0, len - 1)),
  });
  protected readonly current = computed(() => this.list()[this.index()]);
  protected readonly collapsed = computed(
    () => this.ctx.composerFocused() && this.viewport.phone(),
  );

  constructor() {
    // A notification named a request: show that one, not the oldest. It may
    // arrive after the list (a cold start); an unknown id (already answered)
    // leaves the dock as it is.
    effect(() => {
      const id = this.ctx.focusPending();
      if (!id) return;
      const i = this.list().findIndex((p) => p.item.id === id);
      if (i < 0) return;
      untracked(() => {
        this.index.set(i);
        this.ctx.focusPending.set(null);
      });
    });
  }

  protected step(delta: number): void {
    const len = this.list().length;
    this.index.set(Math.max(0, Math.min(len - 1, this.index() + delta)));
  }

  protected expand(): void {
    const el = document.activeElement;
    if (el instanceof HTMLElement) el.blur();
    this.ctx.composerFocused.set(false);
  }

  protected toComposer(text: string): void {
    this.ctx.composerInsert.set({ text, at: Date.now() });
  }
}
