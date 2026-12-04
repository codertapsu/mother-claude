import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  output,
  signal,
} from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NowService } from '../../core/now.service';
import {
  Repeat,
  RepeatKind,
  SchedulePreview,
  WEEK,
  dayShort,
  localInput,
  momentText,
  onceChoices,
  timeOfDay,
  untilText,
  zoneText,
} from '../../core/schedules';
import { IconComponent } from '../../shared/icon.component';

/** What the form starts from: a draft prompt, or the one being edited. */
export interface ScheduleDraft {
  prompt: string;
  repeat?: Repeat;
}

/** Cron examples a tap fills in. */
function cronExamples(): { expr: string; label: string }[] {
  return [
    { expr: '*/30 * * * *', label: tr('Every 30 min') },
    { expr: '0 * * * *', label: tr('Every hour') },
    { expr: '0 9 * * 1-5', label: tr('Weekdays at {time}', { time: timeOfDay('09:00') }) },
    { expr: '0 18 * * 5', label: tr('Fridays at {time}', { time: timeOfDay('18:00') }) },
    {
      expr: '0 9 1 * *',
      label: tr('The 1st of the month at {time}', { time: timeOfDay('09:00') }),
    },
  ];
}

let forms = 0;

/**
 * The scheduler's form (Help › Schedule a prompt): the prompt; *When* —
 * *Once* (a tap: in 30 minutes, 1, 2 or 4 hours, tomorrow at 9:00; or a
 * date and time), *Every day* at a time, *Every week* on chosen days at a
 * time, or *Cron* (an expression, with examples a tap fills in); then what
 * it means — when it sends next, as the computer that runs it counts
 * (`POST …/schedules/preview`, or what is wrong) and, when that computer
 * keeps another time zone, which. Says what happens when the session is
 * busy or ended. Emits `save` with the prompt and the repeat; the caller
 * keeps it.
 */
@Component({
  selector: 'mc-schedule-form',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, TPipe],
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

      <div class="field">
        <span class="field-label" [id]="id + '-when'">{{ 'When' | t }}</span>
        <div class="segmented kinds" role="group" [attr.aria-labelledby]="id + '-when'">
          @for (k of kinds(); track k.id) {
            <button
              type="button"
              [attr.data-kind]="k.id"
              [attr.aria-pressed]="kind() === k.id"
              (click)="kind.set(k.id)"
            >
              {{ k.label }}
            </button>
          }
        </div>
      </div>

      @switch (kind()) {
        @case ('once') {
          <div class="quick" role="group" [attr.aria-label]="'Quick choices' | t">
            @for (c of choices(); track c.id) {
              <button
                type="button"
                class="qbtn"
                [attr.data-choice]="c.id"
                [attr.aria-pressed]="picked() === c.id"
                (click)="pick(c.id, c.at)"
              >
                {{ c.label }}
              </button>
            }
          </div>
          <label class="inline">
            <span>{{ 'At' | t }}</span>
            <input
              type="datetime-local"
              data-field="at"
              [value]="local(onceAt())"
              (change)="setLocal($any($event.target).value)"
            />
          </label>
        }
        @case ('daily') {
          <label class="inline">
            <span>{{ 'At' | t }}</span>
            <input
              type="time"
              data-field="time"
              [value]="time()"
              (change)="setTime($any($event.target).value)"
            />
          </label>
        }
        @case ('weekly') {
          <div class="days" role="group" [attr.aria-label]="'Days of the week' | t">
            @for (d of week; track d) {
              <button
                type="button"
                class="day"
                [attr.data-day]="d"
                [attr.aria-pressed]="days().includes(d)"
                (click)="toggleDay(d)"
              >
                {{ dayName(d) }}
              </button>
            }
          </div>
          <label class="inline">
            <span>{{ 'At' | t }}</span>
            <input
              type="time"
              data-field="time"
              [value]="time()"
              (change)="setTime($any($event.target).value)"
            />
          </label>
        }
        @case ('cron') {
          <label class="field">
            <span class="field-label">{{ 'Cron expression' | t }}</span>
            <input
              class="mono"
              data-field="cron"
              spellcheck="false"
              autocapitalize="off"
              autocomplete="off"
              placeholder="0 9 * * 1-5"
              [value]="expr()"
              (input)="expr.set($any($event.target).value)"
            />
            <span class="field-hint">{{
              'Minute, hour, day of month, month, day of week.' | t
            }}</span>
          </label>
          <div class="quick" role="group" [attr.aria-label]="'Examples' | t">
            @for (e of examples(); track e.expr) {
              <button
                type="button"
                class="qbtn"
                [attr.aria-pressed]="expr().trim() === e.expr"
                (click)="expr.set(e.expr)"
              >
                {{ e.label }} <code>{{ e.expr }}</code>
              </button>
            }
          </div>
        }
      }

      <div class="preview" aria-live="polite">
        @if (problem()) {
          <p class="error-text small" role="alert">{{ problem() }}</p>
        } @else if (previewText()) {
          <p class="small when">
            <mc-icon name="clock" [size]="14" />
            <span>{{ previewText() }}</span>
          </p>
        }
        @if (zoneNote()) {
          <p class="muted small">{{ zoneNote() }}</p>
        }
      </div>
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
      .kinds {
        align-self: flex-start;
      }
      .quick,
      .days {
        display: flex;
        flex-wrap: wrap;
        gap: 0.35rem;
      }
      .qbtn,
      .day {
        font: inherit;
        font-size: 0.82rem;
        padding: 0.3rem 0.7rem;
        min-height: 34px;
        border-radius: 1rem;
        border: 1px solid var(--border);
        background: var(--panel);
        color: var(--text);
        cursor: pointer;
        display: inline-flex;
        align-items: center;
        gap: 0.4rem;
      }
      .day {
        min-width: 3rem;
        justify-content: center;
      }
      .qbtn[aria-pressed='true'],
      .day[aria-pressed='true'] {
        border-color: var(--accent);
        background: var(--accent-soft);
        color: var(--accent-text);
      }
      .qbtn code {
        font-size: 0.75rem;
        color: var(--muted);
      }
      .inline {
        display: flex;
        align-items: center;
        gap: 0.6rem;
        flex-wrap: wrap;
      }
      .inline input {
        width: auto;
      }
      .mono {
        font-family: var(--font-mono, ui-monospace, monospace);
      }
      .preview p,
      .note {
        margin: 0;
      }
      .when {
        display: flex;
        align-items: center;
        gap: 0.4rem;
        font-weight: 500;
      }
      .when mc-icon {
        color: var(--accent-text);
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
  private readonly clock = inject(NowService);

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

  protected readonly id = `sf-${++forms}`;
  protected readonly week = WEEK;
  protected readonly examples = computed(() => cronExamples());

  protected readonly prompt = linkedSignal(() => this.draft().prompt);
  protected readonly kind = linkedSignal<RepeatKind>(() => this.draft().repeat?.kind ?? 'once');
  protected readonly onceAt = linkedSignal(() => {
    const r = this.draft().repeat;
    return r?.kind === 'once' ? r.at : Date.now() + 60 * 60_000;
  });
  /** The quick choice last tapped (its time moves on with the clock). */
  protected readonly picked = linkedSignal<string | null>(() =>
    this.draft().repeat?.kind === 'once' ? null : '1h',
  );
  protected readonly time = linkedSignal(() => {
    const r = this.draft().repeat;
    return r?.kind === 'daily' || r?.kind === 'weekly' ? r.time : '09:00';
  });
  protected readonly days = linkedSignal<number[]>(() => {
    const r = this.draft().repeat;
    return r?.kind === 'weekly' ? [...r.days] : [1, 2, 3, 4, 5];
  });
  protected readonly expr = linkedSignal(() => {
    const r = this.draft().repeat;
    return r?.kind === 'cron' ? r.expr : '0 9 * * 1-5';
  });

  protected readonly kinds = computed(() => [
    { id: 'once' as const, label: tr('Once') },
    { id: 'daily' as const, label: tr('Every day') },
    { id: 'weekly' as const, label: tr('Every week') },
    { id: 'cron' as const, label: tr('Cron') },
  ]);
  protected readonly choices = computed(() => onceChoices(this.clock.now()));

  /** What it sends by, as the server reads it. */
  protected readonly repeat = computed<Repeat>(() => {
    switch (this.kind()) {
      case 'once':
        return { kind: 'once', at: this.onceAt() };
      case 'daily':
        return { kind: 'daily', time: this.time() };
      case 'weekly':
        return { kind: 'weekly', days: this.days(), time: this.time() };
      case 'cron':
        return { kind: 'cron', expr: this.expr().trim() };
    }
  });

  private readonly preview = signal<SchedulePreview | null>(null);
  private readonly previewError = signal('');

  /** What is wrong, before the server is asked. */
  protected readonly problem = computed(() => {
    const r = this.repeat();
    if (r.kind === 'once' && r.at < this.clock.now() - 60_000) {
      return tr('That time has passed: choose one ahead.');
    }
    if (r.kind === 'weekly' && !r.days.length) return tr('Choose at least one day of the week.');
    if (r.kind === 'cron' && !r.expr) return tr('Write a cron expression, or tap an example.');
    return this.previewError();
  });

  protected readonly previewText = computed(() => {
    const now = this.clock.now();
    const r = this.repeat();
    if (r.kind === 'once') {
      return tr('Sends {when} ({until}).', {
        when: momentText(r.at, now),
        until: untilText(r.at, now),
      });
    }
    const next = this.preview()?.next ?? [];
    if (!next.length) return '';
    return tr('Next: {times}', { times: next.map((t) => momentText(t, now)).join(' · ') });
  });

  protected readonly zoneNote = computed(() => {
    if (this.kind() === 'once') return '';
    const zone = zoneText(this.preview()?.zone ?? null, this.clock.now());
    return zone ? tr('These times are the session’s computer’s ({zone}).', { zone }) : '';
  });

  protected readonly canSave = computed(
    () => !!this.prompt().trim() && !this.problem() && this.ready(),
  );
  /** A repeating one is checked by its computer first. */
  private readonly ready = computed(
    () => this.kind() === 'once' || (this.preview()?.next.length ?? 0) > 0,
  );

  constructor() {
    // Ask the computer that runs it when a repeating one sends next.
    let timer: ReturnType<typeof setTimeout> | undefined;
    let asked = 0;
    effect(() => {
      const r = this.repeat();
      const session = this.session();
      clearTimeout(timer);
      if (r.kind === 'once') return;
      this.preview.set(null);
      this.previewError.set('');
      const mine = ++asked;
      timer = setTimeout(async () => {
        try {
          const p = await (this.api() ?? this.pageApi).previewSchedule(session, r);
          if (mine === asked) this.preview.set(p);
        } catch (e) {
          if (mine === asked) this.previewError.set(describeError(e).text);
        }
      }, 300);
    });
    // A quick choice keeps its meaning as the clock moves ("in 2 hours").
    effect(() => {
      const id = this.picked();
      const c = this.choices().find((x) => x.id === id);
      if (c) this.onceAt.set(c.at);
    });
    inject(DestroyRef).onDestroy(() => clearTimeout(timer));
  }

  protected local(ms: number): string {
    return localInput(ms);
  }

  protected dayName(d: number): string {
    return dayShort(d);
  }

  protected pick(id: string, at: number): void {
    this.picked.set(id);
    this.onceAt.set(at);
  }

  protected setLocal(value: string): void {
    const ms = new Date(value).getTime();
    if (Number.isFinite(ms)) {
      this.picked.set(null);
      this.onceAt.set(ms);
    }
  }

  protected setTime(value: string): void {
    if (/^\d{1,2}:\d{2}$/.test(value)) this.time.set(value);
  }

  protected toggleDay(d: number): void {
    this.days.update((list) => (list.includes(d) ? list.filter((x) => x !== d) : [...list, d]));
  }

  protected submit(e: Event): void {
    e.preventDefault();
    if (!this.canSave() || this.saving()) return;
    this.save.emit({ prompt: this.prompt(), repeat: this.repeat() });
  }
}
