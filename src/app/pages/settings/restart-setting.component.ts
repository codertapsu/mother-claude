import {
  ChangeDetectionStrategy,
  Component,
  OnInit,
  computed,
  inject,
  signal,
} from '@angular/core';

import { describeError } from '../../core/api.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NoticeService } from '../../core/notice.service';
import { MAX_KEEP_DAYS } from '../../core/restarts';
import { RestartsService } from '../../core/restarts.service';

/** The days offered when the switch first turns on. */
const DEFAULT_DAYS = 30;

/**
 * How long sessions a restart stopped stay in Sessions (`core/restarts.ts`):
 * sessions that were running when the computer or Mother Claude restarted
 * are kept under *Stopped by a restart* until someone continues or dismisses
 * them — by default — or, with the switch on, for a number of days (1–365,
 * counted from the restart). Nothing is deleted: a session that leaves the
 * group is still under *Show ended sessions* and in a search. This
 * computer's setting (`PUT /api/restarts`: the desktop or a paired device).
 */
@Component({
  selector: 'mc-restart-setting',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    @if (restarts.view(); as v) {
      <div class="list">
        <label class="switch list-row">
          <input
            type="checkbox"
            data-switch="restart-days"
            [checked]="v.keepDays !== null"
            [disabled]="busy()"
            (change)="toggle($any($event.target))"
          />
          <span class="switch-text">
            <span>{{ 'Take sessions stopped by a restart off the list after a while' | t }}</span>
            <span class="muted small">{{ hint() }}</span>
          </span>
        </label>
        <div class="list-row days" [class.off]="v.keepDays === null">
          <label for="restart-days">{{ 'Take them off after' | t }}</label>
          <span class="n">
            <input
              id="restart-days"
              type="number"
              inputmode="numeric"
              step="1"
              min="1"
              [max]="v.maxKeepDays"
              [value]="v.keepDays ?? draft()"
              [disabled]="busy() || v.keepDays === null"
              (change)="setDays($any($event.target))"
            />
            <span>{{ 'days' | t }}</span>
          </span>
          <span class="muted small">{{
            'From 1 to {max}, counted from the restart.' | t: { max: v.maxKeepDays }
          }}</span>
        </div>
      </div>
    }
    @if (error()) {
      <p class="error-text small" role="alert">{{ error() }}</p>
    }
  `,
  styles: [
    `
      .days {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.5rem;
      }
      .days.off {
        opacity: 0.6;
      }
      .n {
        display: inline-flex;
        align-items: center;
        gap: 0.35rem;
      }
      .n input {
        width: 5rem;
      }
    `,
  ],
})
export class RestartSettingComponent implements OnInit {
  protected readonly restarts = inject(RestartsService);
  private readonly notices = inject(NoticeService);

  protected readonly busy = signal(false);
  protected readonly error = signal('');
  /** The days the field offers while the switch is off. */
  protected readonly draft = signal(DEFAULT_DAYS);

  protected readonly hint = computed(() =>
    tr(
      'Sessions that were running when your {computer} or Mother Claude restarted stay in Sessions, under Stopped by a restart, so you can continue them. Off: they stay until you continue or dismiss them. Nothing is deleted.',
      { computer: computerNoun() },
    ),
  );

  ngOnInit(): void {
    void this.load();
  }

  private async load(): Promise<void> {
    try {
      const v = await this.restarts.load();
      if (v.keepDays !== null) this.draft.set(v.keepDays);
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }

  protected async toggle(box: HTMLInputElement): Promise<void> {
    await this.save(box.checked ? (this.restarts.view()?.keepDays ?? this.draft()) : null);
    // What the server keeps: a refused change is undone (the binding's
    // value did not change, so Angular would leave the click shown).
    box.checked = (this.restarts.view()?.keepDays ?? null) !== null;
  }

  protected async setDays(el: HTMLInputElement): Promise<void> {
    const max = this.restarts.view()?.maxKeepDays ?? MAX_KEEP_DAYS;
    const n = Number(el.value);
    if (el.value.trim() === '' || !Number.isInteger(n) || n < 1 || n > max) {
      this.error.set(tr('Choose a whole number of days from 1 to {max}.', { max }));
    } else if (await this.save(n)) {
      this.draft.set(n);
    }
    el.value = String(this.restarts.view()?.keepDays ?? this.draft());
  }

  /** Whether the server took it. */
  private async save(days: number | null): Promise<boolean> {
    this.busy.set(true);
    this.error.set('');
    try {
      await this.restarts.setKeepDays(days);
      this.notices.success(
        days === null
          ? tr('Sessions stopped by a restart stay until you continue or dismiss them.')
          : days === 1
            ? tr('Sessions stopped by a restart leave the list after a day.')
            : tr('Sessions stopped by a restart leave the list after {n} days.', { n: days }),
      );
      return true;
    } catch (e) {
      this.error.set(describeError(e).text);
      return false;
    } finally {
      this.busy.set(false);
    }
  }
}
