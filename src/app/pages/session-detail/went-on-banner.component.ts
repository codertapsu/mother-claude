import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { RouterLink } from '@angular/router';

import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineContext } from '../../core/machine-context';
import { sessionLink } from '../../core/session-links';
import { IconComponent } from '../../shared/icon.component';
import { resetClock } from '../../shared/util';
import { SessionContext } from './session-context';

/**
 * Under the header of a ChatGPT conversation Claude went on with, as ChatGPT's
 * plan was used up (docs/CHATGPT.md "When its plan is used up"): where, and
 * while there is no room, that what is written here goes there.
 */
@Component({
  selector: 'mc-went-on-banner',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, RouterLink, TPipe],
  template: `
    @if (went(); as w) {
      <p role="status">
        <mc-icon name="chat" [size]="15" />
        <span>{{ text() }}</span>
        <a class="btn small" [routerLink]="link(w.session)">{{ 'Open it' | t }}</a>
      </p>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      p {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.45rem;
        margin: 0;
        padding: 0.45rem max(0.75rem, env(safe-area-inset-right)) 0.55rem
          max(0.75rem, env(safe-area-inset-left));
        background: var(--amber-soft);
        border-bottom: 1px solid var(--amber-border);
        font-size: 0.875rem;
        line-height: 1.5;
      }
      mc-icon {
        flex: 0 0 auto;
        color: var(--amber);
      }
      span {
        flex: 1 1 14rem;
      }
    `,
  ],
})
export class WentOnBannerComponent {
  private readonly ctx = inject(SessionContext);
  private readonly machine = inject(MachineContext, { optional: true });

  protected readonly went = computed(() => this.ctx.session()?.wentOn ?? null);
  protected readonly text = computed(() => {
    if (!this.ctx.goesToClaude()) {
      return tr('Claude went on with this conversation while ChatGPT’s plan was used up.');
    }
    const time = resetClock(this.went()?.until);
    return time
      ? tr(
          'ChatGPT’s plan is used up until {time}. Claude goes on with this conversation, and what you write here goes there.',
          { time },
        )
      : tr(
          'ChatGPT’s plan is used up for now. Claude goes on with this conversation, and what you write here goes there.',
        );
  });

  protected link(session: string): unknown[] {
    return sessionLink(session, this.machine?.id ?? null);
  }
}
