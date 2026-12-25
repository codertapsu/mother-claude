import { ChangeDetectionStrategy, Component, input, output } from '@angular/core';

import { TPipe } from '../../core/i18n/t.pipe';
import { SkillRow } from '../../core/skills';
import { IconComponent } from '../icon.component';

/**
 * Skills in a list (docs/SKILLS.md): each opens its sheet. A row says what
 * the skill is for, what to type to use it, and what is special about it —
 * who may start it, that its folder is a link, that the running session does
 * not have it yet.
 */
@Component({
  selector: 'mc-skill-rows',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    <ul>
      @for (s of skills(); track s.name) {
        <li [attr.data-skill]="s.name">
          <button type="button" (click)="opened.emit(s)">
            <mc-icon name="book" [size]="16" />
            <span class="grow">
              <span class="line">
                <strong>{{ s.name }}</strong>
                <code class="small">{{ s.command }}</code>
                @if (s.loaded === false) {
                  <span class="chip wait">{{ 'Not loaded yet' | t }}</span>
                }
                @if (!s.byItself) {
                  <span class="chip">{{ 'Only you start it' | t }}</span>
                }
                @if (!s.byHand) {
                  <span class="chip">{{ 'Only Claude starts it' | t }}</span>
                }
                @if (s.linked) {
                  <span class="chip" [title]="s.linked">{{ 'Link' | t }}</span>
                }
              </span>
              <span class="muted small desc">{{
                s.description || ('It does not say what it is for.' | t)
              }}</span>
            </span>
            <mc-icon class="go" name="chevronRight" [size]="15" />
          </button>
        </li>
      }
    </ul>
  `,
  styles: [
    `
      ul {
        list-style: none;
        margin: 0;
        padding: 0;
      }
      li {
        border-top: 1px solid var(--border);
      }
      li:first-child {
        border-top: 0;
      }
      button {
        appearance: none;
        width: 100%;
        border: 0;
        background: transparent;
        color: inherit;
        font: inherit;
        text-align: left;
        cursor: pointer;
        display: flex;
        gap: 0.6rem;
        align-items: flex-start;
        padding: 0.6rem 0.35rem;
        border-radius: 0.4rem;
      }
      button:hover {
        background: var(--panel-2);
      }
      mc-icon {
        color: var(--muted);
        margin-top: 0.15rem;
      }
      .go {
        align-self: center;
        margin: 0;
      }
      .grow {
        flex: 1 1 auto;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 0.15rem;
      }
      .line {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.2rem 0.5rem;
      }
      strong {
        font-weight: 500;
        overflow-wrap: anywhere;
      }
      code {
        font-family: var(--mono);
        color: var(--muted);
        overflow-wrap: anywhere;
      }
      .desc {
        display: -webkit-box;
        -webkit-line-clamp: 2;
        -webkit-box-orient: vertical;
        overflow: hidden;
        overflow-wrap: anywhere;
      }
      .chip {
        font-size: 0.72rem;
        padding: 0.05rem 0.45rem;
        border-radius: 1rem;
        border: 1px solid var(--border);
        color: var(--muted);
        white-space: nowrap;
      }
      .chip.wait {
        border-color: var(--amber-border);
        color: var(--amber);
      }
    `,
  ],
})
export class SkillRowsComponent {
  readonly skills = input.required<SkillRow[]>();
  readonly opened = output<SkillRow>();
}
