import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  linkedSignal,
  output,
  viewChild,
} from '@angular/core';

import { ApiService } from '../../core/api.service';
import { TPipe } from '../../core/i18n/t.pipe';
import { Repeat } from '../../core/schedules';
import { IconComponent } from '../../shared/icon.component';
import { AskPreview, RepeatPickerComponent } from '../../shared/repeat-picker.component';

/** What the form starts from: a draft prompt, or the one being edited. */
export interface ScheduleDraft {
  prompt: string;
  repeat?: Repeat;
}

/**
 * The scheduler's form (Help › Schedule a prompt): the prompt; *When*
 * (`RepeatPickerComponent`: once, every day, every week or a cron
 * expression, and when it sends next as the session's computer counts it,
 * `POST …/schedules/preview`). Says what happens when the session is busy
 * or ended. Emits `save` with the prompt and the repeat; the caller keeps
 * it.
 */
@Component({
  selector: 'mc-schedule-form',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, RepeatPickerComponent, TPipe],
  template: `
    <form class="sf" (submit)="submit($event)">
      <label class="field">
        <span class="field-label">{{ 'Prompt' | t }}</span>
        <textarea
          rows="4"
          data-field="prompt"
          [value]="prompt()"
          [placeholder]="'What should the session do then?' | t"
          (input)="prompt.set($any($event.target).value)"
        ></textarea>
      </label>

      <mc-repeat-picker [initial]="draft().repeat" [ask]="ask()" purpose="prompt" />
      <p class="muted small note">
        {{
          'Mother Claude sends it by itself: no tokens are used until then. If the session is busy at that time, it waits up to an hour for its turn to end; an ended session is continued with it.'
            | t
        }}
      </p>

      <div class="acts">
        <button class="btn primary" type="submit" [disabled]="!canSave() || saving()">
          <mc-icon name="clock" [size]="15" />
          {{ saving() ? ('Saving…' | t) : editing() ? ('Save' | t) : ('Schedule prompt' | t) }}
        </button>
        <button class="btn ghost" type="button" (click)="cancelled.emit()">
          {{ 'Cancel' | t }}
        </button>
      </div>
    </form>
  `,
  styles: [
    `
      .sf {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
      }
      .field {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        min-width: 0;
      }
      textarea {
        resize: vertical;
        min-height: 5.5rem;
      }
      .note {
        margin: 0;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.45rem;
      }
    `,
  ],
})
export class ScheduleFormComponent {
  private readonly pageApi = inject(ApiService);
  private readonly picker = viewChild(RepeatPickerComponent);

  /** The session it is for (its computer counts the times). */
  readonly session = input.required<string>();
  /** That computer's API, when it isn't the page's (Sessions › Scheduled
   * lists every computer's). */
  readonly api = input<ApiService | null>(null);
  readonly draft = input<ScheduleDraft>({ prompt: '' });
  /** An existing one: *Save* rather than *Schedule*. */
  readonly editing = input(false);
  readonly saving = input(false);
  readonly save = output<{ prompt: string; repeat: Repeat }>();
  readonly cancelled = output<void>();

  protected readonly prompt = linkedSignal(() => this.draft().prompt);

  /** The session's computer says when a repeating one sends next. */
  protected readonly ask = computed<AskPreview>(() => {
    const session = this.session();
    const api = this.api() ?? this.pageApi;
    return (repeat) => api.previewSchedule(session, repeat);
  });

  protected readonly canSave = computed(
    () => !!this.prompt().trim() && (this.picker()?.ok() ?? false),
  );

  protected submit(e: Event): void {
    e.preventDefault();
    const repeat = this.picker()?.repeat();
    if (!this.canSave() || this.saving() || !repeat) return;
    this.save.emit({ prompt: this.prompt(), repeat });
  }
}
