import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  input,
  signal,
  untracked,
} from '@angular/core';

import { fileSize } from '../../core/browser';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { SkillLook, SkillNote, isWarning, noteText } from '../../core/skills';
import { skillError, skillText } from '../../core/skills-text';
import { IconComponent } from '../icon.component';

/** Items of a note shown before the rest is folded away. */
const ITEMS_SHOWN = 4;

/** A file opened on the page: its text, or why there is none. */
interface OpenFile {
  text?: string;
  why?: string;
}

/**
 * Everything about a skill (docs/SKILLS.md "What you are shown first"): what
 * it is for, who starts it, what it could do — commands that run by
 * themselves, tools used without asking, programs — then its `SKILL.md`
 * whole and its files, each opened in place. Shown before a skill is added,
 * and for one that is there.
 */
@Component({
  selector: 'mc-skill-look',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
  template: `
    @let l = look();
    @if (l.description) {
      <p class="for">{{ l.description }}</p>
    }
    @if (l.when) {
      <p class="muted small">{{ 'When to use it: {when}' | t: { when: l.when } }}</p>
    }
    <p class="muted small">
      <code>{{ command() || l.command }}</code>
      · {{ starts() }}
    </p>
    @if (l.problem) {
      <p class="notice error small" role="alert">{{ words(l.problem) }}</p>
    }
    @if (l.notes.length) {
      <ul class="notes" [attr.aria-label]="'What to know about it' | t">
        @for (n of l.notes; track n.about) {
          <li [class.warn]="warns(n)" [attr.data-about]="n.about">
            <mc-icon [name]="warns(n) ? 'alert' : 'info'" [size]="15" />
            <div>
              <span>{{ says(n) }}</span>
              @if (n.items.length) {
                <ul class="items">
                  @for (i of n.items.slice(0, shown); track $index) {
                    <li>
                      <code>{{ i }}</code>
                    </li>
                  }
                </ul>
                @if (n.items.length > shown) {
                  <details>
                    <summary>
                      {{ '{n} more' | t: { n: n.items.length - shown } }}
                    </summary>
                    <ul class="items">
                      @for (i of n.items.slice(shown); track $index) {
                        <li>
                          <code>{{ i }}</code>
                        </li>
                      }
                    </ul>
                  </details>
                }
              }
            </div>
          </li>
        }
      </ul>
    }
    <details class="part" open>
      <summary>SKILL.md</summary>
      <pre class="text" tabindex="0">{{ l.text }}</pre>
    </details>
    @if (others().length) {
      <h3>{{ 'Its other files' | t }}</h3>
      @for (f of others(); track f.path) {
        @if (f.text) {
          <details class="part" (toggle)="toggled(f.path, $any($event.target).open)">
            <summary>
              <span class="path">{{ f.path }}</span>
              <span class="muted small">{{ size(f.bytes) }}</span>
            </summary>
            @if (opened()[f.path]; as o) {
              @if (o.why) {
                <p class="muted small">{{ o.why }}</p>
              } @else {
                <pre class="text" tabindex="0">{{ o.text }}</pre>
              }
            } @else {
              <p class="muted small">{{ 'Loading…' | t }}</p>
            }
          </details>
        } @else {
          <p class="file">
            <span class="path">{{ f.path }}</span>
            <span class="muted small">{{ size(f.bytes) }} · {{ 'not a text' | t }}</span>
          </p>
        }
      }
    }
    @if (l.leftOut.length) {
      <p class="muted small">
        {{ 'Not taken along: {names}' | t: { names: l.leftOut.join(', ') } }}
      </p>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      p {
        margin: 0 0 0.5rem;
        overflow-wrap: anywhere;
      }
      h3 {
        margin: 0.75rem 0 0.35rem;
        font-size: 0.85rem;
        font-weight: 500;
      }
      .notes {
        list-style: none;
        margin: 0.5rem 0 0.75rem;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
      }
      .notes > li {
        display: flex;
        gap: 0.5rem;
        align-items: flex-start;
        font-size: 0.86rem;
        padding: 0.45rem 0.6rem;
        border: 1px solid var(--border);
        border-radius: 0.5rem;
      }
      .notes > li.warn {
        border-color: var(--amber-border);
      }
      .notes > li.warn mc-icon {
        color: var(--amber);
      }
      .notes mc-icon {
        margin-top: 0.15rem;
        color: var(--muted);
      }
      .notes div {
        min-width: 0;
      }
      .items {
        list-style: none;
        margin: 0.25rem 0 0;
        padding: 0;
      }
      code {
        font-family: var(--mono);
        font-size: 0.8rem;
        overflow-wrap: anywhere;
        white-space: pre-wrap;
      }
      .part {
        border-top: 1px solid var(--border);
        padding: 0.45rem 0;
      }
      summary {
        cursor: pointer;
      }
      .path {
        font-family: var(--mono);
        font-size: 0.82rem;
        overflow-wrap: anywhere;
        margin-right: 0.5rem;
      }
      .file {
        border-top: 1px solid var(--border);
        margin: 0;
        padding: 0.45rem 0;
      }
      .text {
        max-height: 16rem;
        overflow: auto;
        margin: 0.4rem 0 0;
        padding: 0.6rem;
        border-radius: 0.4rem;
        background: var(--panel-2, var(--panel));
        font-size: 0.8rem;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class SkillLookComponent {
  readonly look = input.required<SkillLook>();
  /** What will call it, where that is not decided yet (else its own). */
  readonly command = input('');
  /** Reads one of its files (`text` null for one that is no text). */
  readonly read = input.required<(path: string) => Promise<{ text: string | null }>>();

  protected readonly shown = ITEMS_SHOWN;
  protected readonly says = noteText;
  protected readonly warns = (n: SkillNote) => isWarning(n);
  protected readonly size = fileSize;
  protected readonly words = skillText;
  protected readonly opened = signal<Record<string, OpenFile>>({});
  protected readonly others = computed(() =>
    this.look().files.filter((f) => f.path !== 'SKILL.md'),
  );
  protected readonly starts = computed(() => {
    const l = this.look();
    if (!l.byItself && !l.byHand) return tr('Nobody can start it as it is.');
    if (!l.byItself) return tr('Only you start it: Claude never uses it by itself.');
    if (!l.byHand) return tr('Claude uses it by itself when it fits. It is not in the / menu.');
    return tr('Claude uses it by itself when it fits, and you can call it.');
  });

  constructor() {
    // Another skill: nothing of it is open yet.
    effect(() => {
      this.look();
      untracked(() => this.opened.set({}));
    });
  }

  protected async toggled(path: string, open: boolean): Promise<void> {
    if (!open || this.opened()[path]) return;
    const look = this.look();
    let file: OpenFile;
    try {
      const { text } = await this.read()(path);
      file = text === null ? { why: tr('This file is not a text.') } : { text };
    } catch (e) {
      file = { why: skillError(e) };
    }
    if (this.look() === look) this.opened.update((o) => ({ ...o, [path]: file }));
  }
}
