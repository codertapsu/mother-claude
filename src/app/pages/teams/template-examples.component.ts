import { ChangeDetectionStrategy, Component, input, output } from '@angular/core';

import { TPipe } from '../../core/i18n/t.pipe';
import { TemplateExample } from '../../core/teams';
import { CopyButtonComponent } from '../../shared/copy-button.component';
import { IconComponent } from '../../shared/icon.component';

/**
 * A template's worked examples (docs/TEAMS.md "Examples"): what to have
 * ready, the brief to give its team, and what comes out — the brief to
 * copy, or to start a team with. They are the template's, in its own
 * words: a team never reads them.
 */
@Component({
  selector: 'mc-template-examples',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [CopyButtonComponent, IconComponent, TPipe],
  template: `
    @for (x of examples(); track $index) {
      <article class="example">
        <h4>{{ x.title }}</h4>
        @if (x.setup) {
          <p>
            <strong>{{ 'Before you start:' | t }}</strong> {{ x.setup }}
          </p>
        }
        <div class="brief-head">
          <strong>{{ 'The brief' | t }}</strong>
          <span class="spacer"></span>
          <mc-copy-button
            [text]="x.brief"
            [label]="'Copy' | t"
            [ariaLabel]="'Copy the brief “{title}”' | t: { title: x.title }"
          />
          @if (canStart()) {
            <button class="btn small primary" type="button" name="use" (click)="use.emit(x)">
              <mc-icon name="play" [size]="14" /> {{ 'Start a team with it' | t }}
            </button>
          }
        </div>
        <pre class="brief" tabindex="0" [attr.aria-label]="'The brief' | t">{{ x.brief }}</pre>
        @if (x.outcome) {
          <p>
            <strong>{{ 'What comes out:' | t }}</strong> {{ x.outcome }}
          </p>
        }
      </article>
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
      }
      .example {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        padding: 0.7rem 0.8rem;
        border: 1px solid var(--border);
        border-radius: var(--radius);
      }
      h4 {
        margin: 0;
        font-size: 0.95rem;
      }
      p {
        margin: 0;
        font-size: 0.88rem;
        line-height: 1.45;
        overflow-wrap: anywhere;
      }
      .brief-head {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.35rem;
        font-size: 0.88rem;
      }
      .spacer {
        flex: 1;
      }
      .brief {
        margin: 0;
        max-height: 16rem;
        overflow: auto;
        padding: 0.55rem 0.7rem;
        border-radius: var(--radius-sm);
        background: var(--code-bg);
        font-family: var(--mono);
        font-size: 0.8rem;
        line-height: 1.45;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class TemplateExamplesComponent {
  readonly examples = input<readonly TemplateExample[]>([]);
  /** Offer *Start a team with it* (not for a running team's template). */
  readonly canStart = input(true);
  /** An example to start a team with: its template, its brief. */
  readonly use = output<TemplateExample>();
}
