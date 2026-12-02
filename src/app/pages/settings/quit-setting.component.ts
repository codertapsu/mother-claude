import {
  ChangeDetectionStrategy,
  Component,
  OnInit,
  computed,
  inject,
  signal,
} from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { hostOsSignal, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { QuitView } from '../../core/machines';
import { NoticeService } from '../../core/notice.service';

/**
 * *Ask before quitting* (`quit.rs`): a desktop setting, on by default. On,
 * the desktop app asks before a shortcut or its window's close button quits
 * it — ⌘Q and ⌘W on a Mac, the close button and Alt+F4 on Windows — in a
 * native dialog (*Quit* / *Cancel*), so a stray key doesn't disconnect your
 * phone and your other computers or leave the sessions it started out of
 * reach. The tray's *Quit* and an update's restart don't ask. Kept by the
 * server (`PUT /api/app/quit`, the desktop only), where the app's own quit
 * handling reads it.
 */
@Component({
  selector: 'mc-quit-setting',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [TPipe],
  template: `
    @if (view(); as v) {
      <label class="switch list-row">
        <input
          type="checkbox"
          data-switch="quit"
          [checked]="v.ask"
          [disabled]="busy()"
          (change)="set($any($event.target).checked)"
        />
        <span class="switch-text">
          <span>{{ 'Ask before quitting' | t }}</span>
          <span class="muted small">{{ hint() }}</span>
        </span>
      </label>
    }
    @if (error()) {
      <p class="error-text small" role="alert">{{ error() }}</p>
    }
  `,
})
export class QuitSettingComponent implements OnInit {
  private readonly api = inject(ApiService);
  private readonly notices = inject(NoticeService);

  protected readonly view = signal<QuitView | null>(null);
  protected readonly busy = signal(false);
  protected readonly error = signal('');

  /** What asks, in the keys of this computer's system. */
  protected readonly hint = computed(() =>
    hostOsSignal() === 'macos'
      ? tr(
          '⌘Q, ⌘W or closing the window asks first, so a stray shortcut doesn’t disconnect your phone and your other computers.',
        )
      : tr(
          'Closing the window or Alt+F4 asks first, so a stray click doesn’t disconnect your phone and your other computers.',
        ),
  );

  ngOnInit(): void {
    void this.load();
  }

  private async load(): Promise<void> {
    try {
      this.view.set(await this.api.getQuitSetting());
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }

  protected async set(ask: boolean): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      this.view.set(await this.api.setQuitSetting(ask));
      this.notices.success(
        ask ? tr('Mother Claude asks before quitting.') : tr('Mother Claude quits without asking.'),
      );
    } catch (e) {
      this.error.set(describeError(e).text);
      // The switch shows what the server keeps.
      const v = this.view();
      this.view.set(v ? { ...v } : v);
    } finally {
      this.busy.set(false);
    }
  }
}
