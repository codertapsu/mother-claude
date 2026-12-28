import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  untracked,
} from '@angular/core';

import { ChatGptService } from '../core/chatgpt.service';
import { DefaultsService } from '../core/defaults.service';
import { TPipe } from '../core/i18n/t.pipe';
import { chatGptModels, claudeModels } from '../core/model-options';
import type { RoleRunner } from '../core/teams';

/**
 * Which model something runs on, chosen from the ones its maker lists: Claude
 * Code's for the account, ChatGPT's for its plan (`core/model-options.ts`).
 * Never typed: a name nobody knows would only fail when a session starts. One
 * chosen earlier that is no longer listed stays, marked as such.
 *
 * `none`: what no choice means ("Default"), the first entry; without it one
 * has to be chosen. `mixed`: what stands there while it speaks for several
 * things that do not run on the same one. `defaults` and `chatGpt` are another
 * computer's, when it runs there.
 */
@Component({
  selector: 'mc-model-select',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    <select
      [attr.name]="name() || null"
      [attr.aria-label]="label() || null"
      [disabled]="disabled()"
      (change)="picked.emit($any($event.target).value)"
    >
      @if (mixed(); as text) {
        <option value="-" disabled selected>{{ text }}</option>
      }
      @if (none(); as text) {
        <option value="" [selected]="!value() && !mixed()">{{ text }}</option>
      }
      @for (g of groups(); track g.label) {
        @if (g.label) {
          <optgroup [label]="g.label">
            @for (m of g.models; track m.value) {
              <option [value]="m.value" [title]="m.title" [selected]="m.value === value()">
                {{ m.label }}
              </option>
            }
          </optgroup>
        } @else {
          @for (m of g.models; track m.value) {
            <option [value]="m.value" [title]="m.title" [selected]="m.value === value()">
              {{ m.label }}
            </option>
          }
        }
      }
      @if (reading()) {
        <option value="" disabled>{{ 'Reading the models…' | t }}</option>
      }
    </select>
  `,
  styles: [
    `
      :host {
        display: block;
        min-width: 0;
      }
    `,
  ],
})
export class ModelSelectComponent {
  private readonly ownDefaults = inject(DefaultsService);
  private readonly ownChatGpt = inject(ChatGptService);

  /** The model chosen ('': none). */
  readonly value = input.required<string>();
  /** Whose models. */
  readonly assistant = input<RoleRunner>('claude');
  readonly none = input('');
  readonly mixed = input('');
  /** The Claude account it runs under ('': the Default's). */
  readonly account = input('');
  readonly defaults = input<DefaultsService | null>(null);
  readonly chatGpt = input<ChatGptService | null>(null);
  /** A name (`opus`) left out, with the model it means now. */
  readonly without = input('');
  readonly name = input('');
  /** For screen readers, where no label is around it. */
  readonly label = input('');
  readonly disabled = input(false);
  readonly picked = output<string>();

  private readonly claude = computed(() => this.defaults() ?? this.ownDefaults);
  private readonly codex = computed(() => this.chatGpt() ?? this.ownChatGpt);

  protected readonly groups = computed(() =>
    this.assistant() === 'chatgpt'
      ? chatGptModels(this.codex().models(), this.value())
      : claudeModels(this.claude().of(this.account())(), this.value(), this.without()),
  );
  protected readonly reading = computed(() =>
    this.assistant() === 'chatgpt'
      ? this.codex().asking()
      : this.claude().reading(this.account())(),
  );

  constructor() {
    effect(() => {
      if (this.assistant() === 'chatgpt') {
        const codex = this.codex();
        untracked(() => codex.ensureLoaded());
        // They are there once ChatGPT is turned on and signed in.
        if (codex.ready()) untracked(() => void codex.ensureModels());
      } else {
        const [claude, account] = [this.claude(), this.account()];
        untracked(() => void claude.load(account));
      }
    });
  }
}
