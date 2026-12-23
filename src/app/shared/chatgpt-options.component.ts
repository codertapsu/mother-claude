import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  input,
  signal,
  untracked,
} from '@angular/core';
import { FormsModule } from '@angular/forms';

import { AuthService } from '../core/auth.service';
import { CHATGPT_ACCESS, chatGptEfforts, defaultChatGptModel } from '../core/chatgpt';
import { ChatGptService } from '../core/chatgpt.service';
import { TPipe } from '../core/i18n/t.pipe';
import { ChatGptAccess } from '../core/models';
import { effortLabel } from './util';

/** What a new ChatGPT conversation runs with; what is not chosen is
 * ChatGPT's own default. */
export interface ChatGptOverrides {
  model?: string;
  effort?: string;
  access: ChatGptAccess;
}

/**
 * Model, effort and what it may do, for a new ChatGPT conversation
 * (docs/CHATGPT.md), as `mc-launch-options` is for a Claude session: the
 * models and efforts are the ones ChatGPT offers this person. *Full access*
 * is only for clients allowed to take dangerous actions. `service` is
 * another computer's, when it starts there.
 */
@Component({
  selector: 'mc-chatgpt-options',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [FormsModule, TPipe],
  template: `
    <div class="opts">
      <label class="field">
        <span class="field-label">{{ 'Model' | t }}</span>
        <select [ngModel]="model()" (ngModelChange)="pickModel($event)">
          <option value="">
            {{
              usual()
                ? ('Default — {value}' | t: { value: usual()?.name })
                : ('Default||setting' | t)
            }}
          </option>
          @for (m of models(); track m.id) {
            <option [value]="m.id" [title]="m.description">{{ m.name }}</option>
          }
        </select>
      </label>
      <label class="field">
        <span class="field-label">{{ 'Effort' | t }}</span>
        <select [ngModel]="effort()" (ngModelChange)="effort.set($event)">
          <option value="">
            {{
              current()?.defaultEffort
                ? ('Default — {value}' | t: { value: label(current()?.defaultEffort) })
                : ('Default||setting' | t)
            }}
          </option>
          @for (e of efforts(); track e) {
            <option [value]="e">{{ label(e) }}</option>
          }
        </select>
      </label>
      <label class="field">
        <span class="field-label">{{ 'What ChatGPT may do' | t }}</span>
        <select [ngModel]="access()" (ngModelChange)="access.set($event)">
          @for (a of accesses; track a.value) {
            <option [value]="a.value" [disabled]="a.dangerous && !canDangerous()">
              {{ a.label | t }} — {{ a.hint | t }}
            </option>
          }
        </select>
      </label>
    </div>
    @if (!canDangerous()) {
      <p class="field-hint">
        {{
          '“Full access” can only be chosen on the desktop (or on a device allowed to take dangerous actions).'
            | t
        }}
      </p>
    }
  `,
  styles: [
    `
      .opts {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
        gap: 0.75rem;
      }
      .field-hint {
        margin: 0.4rem 0 0;
      }
    `,
  ],
})
export class ChatGptOptionsComponent {
  readonly service = input.required<ChatGptService>();
  protected readonly canDangerous = inject(AuthService).canDangerous;

  protected readonly accesses = CHATGPT_ACCESS;
  protected readonly label = effortLabel;
  protected readonly model = signal('');
  protected readonly effort = signal('');
  protected readonly access = signal<ChatGptAccess>('folder');

  protected readonly models = computed(() => this.service().models());
  /** The model ChatGPT takes when none is chosen. */
  protected readonly usual = computed(() => defaultChatGptModel(this.models()));
  protected readonly current = computed(
    () => this.models().find((m) => m.id === this.model()) ?? this.usual(),
  );
  protected readonly efforts = computed(() => chatGptEfforts(this.models(), this.current()?.id));

  readonly value = computed<ChatGptOverrides>(() => ({
    ...(this.model() ? { model: this.model() } : {}),
    ...(this.effort() ? { effort: this.effort() } : {}),
    access: this.access(),
  }));

  constructor() {
    // Another computer's models are its own: what was chosen may not be one.
    effect(() => {
      this.service();
      untracked(() => {
        this.model.set('');
        this.effort.set('');
      });
    });
    // They are there once ChatGPT is turned on and signed in.
    effect(() => {
      const service = this.service();
      service.ready();
      untracked(() => void service.ensureModels());
    });
  }

  /** Another model may not take the effort chosen. */
  protected pickModel(id: string): void {
    this.model.set(id);
    if (!this.efforts().includes(this.effort())) this.effort.set('');
  }
}
