import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';

import { describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { ChatGptFallback } from '../../core/chatgpt';
import { ChatGptService } from '../../core/chatgpt.service';
import { DefaultsService } from '../../core/defaults.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { claudeEfforts, modelNow } from '../../core/model-options';
import { ModelSelectComponent } from '../../shared/model-select.component';
import { PERMISSION_MODES, effortLabel, modeLabel } from '../../shared/util';

/**
 * What happens once ChatGPT's plan is used up (docs/CHATGPT.md "When its plan
 * is used up"): Claude goes on with its conversations and its roles of a team,
 * with the model, effort and permissions set here, or they wait. The desktop's
 * to change; a phone reads it. Nothing with a server that does not know it.
 */
@Component({
  selector: 'mc-chatgpt-fallback',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ModelSelectComponent, TPipe],
  template: `
    @if (set(); as f) {
      @if (isDesktop()) {
        <label class="switch">
          <input
            type="checkbox"
            data-switch="chatgpt-fallback"
            [checked]="f.on"
            [disabled]="busy()"
            (change)="change({ on: $any($event.target).checked })"
          />
          <span class="switch-text">
            <span>{{ 'When its plan is used up, Claude goes on' | t }}</span>
            <span class="muted small">{{ words() }}</span>
          </span>
        </label>
        @if (f.on) {
          <div class="with">
            <label class="field">
              <span class="field-label">{{ 'Model' | t }}</span>
              <mc-model-select
                name="fallback-model"
                [value]="f.model"
                [disabled]="busy()"
                (picked)="change({ model: $event })"
              />
            </label>
            <label class="field">
              <span class="field-label">{{ 'Effort' | t }}</span>
              <select
                name="fallback-effort"
                [disabled]="busy() || !efforts().length"
                (change)="change({ effort: $any($event.target).value })"
              >
                <option value="" [selected]="!f.effort">{{ "The model's own" | t }}</option>
                @for (e of efforts(); track e) {
                  <option [value]="e" [selected]="e === f.effort">{{ label(e) }}</option>
                }
              </select>
            </label>
            <label class="field">
              <span class="field-label">{{ 'Permissions' | t }}</span>
              <select
                name="fallback-mode"
                [disabled]="busy()"
                (change)="change({ permissionMode: $any($event.target).value })"
              >
                @for (m of modes; track m.value) {
                  <option [value]="m.value" [selected]="m.value === f.permissionMode">
                    {{ m.label | t }} — {{ m.hint | t }}
                  </option>
                }
              </select>
            </label>
          </div>
        }
      } @else {
        <p class="small">{{ phone() }}</p>
      }
      @if (error()) {
        <p class="error-text small" role="alert">{{ error() }}</p>
      }
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      p {
        margin: 0;
      }
      .with {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr));
        gap: 0.6rem;
        margin-top: 0.6rem;
      }
    `,
  ],
})
export class ChatGptFallbackComponent {
  private readonly chatgpt = inject(ChatGptService);
  private readonly defaults = inject(DefaultsService);
  private readonly auth = inject(AuthService);
  protected readonly isDesktop = this.auth.isDesktop;

  protected readonly set = computed(() => this.chatgpt.view()?.fallback ?? null);
  /** (One that only plans would not go on with anything.) */
  protected readonly modes = PERMISSION_MODES.filter((m) => m.value !== 'plan');
  protected readonly label = effortLabel;
  protected readonly efforts = computed(() =>
    claudeEfforts(this.defaults.of('')(), this.set()?.model ?? ''),
  );
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  protected readonly words = computed(() => {
    if (!this.set()?.on) {
      return tr(
        'Its roles in teams wait until there is room again, and its conversations until you go on with them then.',
      );
    }
    return tr(
      'It goes on in the same folder with what ChatGPT was doing, and a role of a team is ChatGPT’s again once there is room. What was said goes to Anthropic then. Pictures wait.',
    );
  });
  /** What a phone reads. */
  protected readonly phone = computed(() => {
    const f = this.set();
    if (!f?.on) return tr('When its plan is used up, its conversations and roles wait.');
    const model = modelNow(this.defaults.of('')(), f.model);
    const how = [model, f.effort && effortLabel(f.effort), modeLabel(f.permissionMode)];
    return tr(
      'When its plan is used up, Claude goes on: {how}. Change that in Mother Claude on the {computer}.',
      { how: how.filter(Boolean).join(' · '), computer: computerNoun() },
    );
  });

  constructor() {
    void this.defaults.load();
  }

  protected async change(to: Partial<ChatGptFallback>): Promise<void> {
    const now = this.set();
    if (!now || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const next = { ...now, ...to };
      // One the new model does not take: its own.
      const takes = claudeEfforts(this.defaults.of('')(), next.model);
      const effort = next.effort && takes.includes(next.effort) ? next.effort : null;
      await this.chatgpt.setFallback({ ...next, effort });
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }
}
