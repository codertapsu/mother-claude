import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  signal,
  untracked,
} from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineContext } from '../../core/machine-context';
import { SessionSummary } from '../../core/models';
import { NoticeService } from '../../core/notice.service';
import { NowService } from '../../core/now.service';
import { RealtimeService } from '../../core/realtime.service';
import {
  Repeat,
  ScheduledPrompt,
  lastText,
  momentText,
  repeatText,
  scheduledChip,
  stateText,
} from '../../core/schedules';
import { IconComponent } from '../../shared/icon.component';
import { SheetComponent } from '../../shared/sheet.component';
import { ScheduleDraft, ScheduleFormComponent } from './schedule-form.component';
import { SessionContext } from './session-context';

/** How often an open list reads another computer's session again (its
 * schedule frames don't come here). */
const REMOTE_EVERY_MS = 5000;

/**
 * A session's scheduled prompts (Help › Schedule a prompt; `claude::
 * schedule`): a chip in its header row once one keeps a time — when the
 * next sends (*Prompt in 2 h*), that one waits, or that they are paused —
 * that opens a sheet with them: each one's prompt, when it sends (*Every
 * day at 09:00*, *Next today 16:05 (in 2 h)*), how its last run went, and
 * *Edit*, *Pause* or *Resume*, *Send now* and *Remove* (asked twice); *New
 * schedule* on top. The
 * composer's *Schedule…* opens the same sheet on its form with the draft
 * (`SessionContext.scheduling`), and a prompt kept from it lets the
 * composer's draft go (`SessionContext.scheduled`). Read again on every
 * `{t:'schedules'}` frame for this session, when its summary changes and,
 * for another computer's session (kept and sent there, through its proxy),
 * every few seconds while the list is open.
 */
@Component({
  selector: 'mc-session-schedules',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [IconComponent, ScheduleFormComponent, SheetComponent, TPipe],
  host: { style: 'display: contents' },
  template: `
    @if (chip(); as c) {
      <button
        class="pick"
        type="button"
        data-chip="schedules"
        [class.warn]="c.tone === 'amber'"
        [class.off]="c.tone === 'muted'"
        [title]="c.title"
        [attr.aria-label]="c.title"
        (click)="openList()"
      >
        <mc-icon [name]="c.tone === 'muted' ? 'pause' : 'clock'" [size]="13" />
        <span class="pv">{{ c.text }}</span>
      </button>
    }

    <mc-sheet [open]="opened()" [title]="title()" (closed)="close()">
      @if (mode() === 'form') {
        <mc-schedule-form
          [session]="session().id"
          [draft]="draft()"
          [editing]="!!editingId()"
          [saving]="busy() === 'save'"
          (save)="save($event)"
          (cancelled)="afterForm()"
        />
        @if (error()) {
          <p class="error-text small" role="alert">{{ error() }}</p>
        }
      } @else {
        <div class="head">
          <p class="muted small lead">
            {{
              'Prompts Mother Claude sends this session by itself, at their time: no tokens until then.'
                | t
            }}
          </p>
          <button class="btn primary small" type="button" (click)="openForm(null)">
            <mc-icon name="plus" [size]="14" /> {{ 'New schedule' | t }}
          </button>
        </div>
        @if (error()) {
          <p class="error-text small" role="alert">{{ error() }}</p>
        }
        @if (list(); as l) {
          @if (l.length) {
            <ul class="list">
              @for (s of l; track s.id) {
                <li
                  class="item"
                  [attr.data-id]="s.id"
                  [class.off]="!s.enabled || s.nextAt === undefined"
                >
                  <p class="prompt">{{ s.prompt }}</p>
                  <p class="small meta">
                    <span class="repeat">{{ repeatLine(s) }}</span>
                    <span class="state" [class.warn]="!!s.waiting">{{ stateLine(s) }}</span>
                  </p>
                  @if (s.last) {
                    <p
                      class="small last"
                      [class.bad]="s.last.outcome === 'failed' || s.last.outcome === 'missed'"
                    >
                      {{ lastLine(s) }}
                    </p>
                  }
                  @if (confirming() === s.id) {
                    <div class="acts">
                      <span class="small">{{ 'Remove this scheduled prompt?' | t }}</span>
                      <button
                        class="btn danger small"
                        type="button"
                        [disabled]="!!busy()"
                        (click)="remove(s)"
                      >
                        {{ 'Remove' | t }}
                      </button>
                      <button class="btn ghost small" type="button" (click)="confirming.set(null)">
                        {{ 'Keep it' | t }}
                      </button>
                    </div>
                  } @else {
                    <div class="acts">
                      <button
                        class="btn ghost small"
                        type="button"
                        [disabled]="!!busy()"
                        (click)="openForm(s)"
                      >
                        <mc-icon name="edit" [size]="13" /> {{ 'Edit' | t }}
                      </button>
                      @if (s.nextAt !== undefined) {
                        <button
                          class="btn ghost small"
                          type="button"
                          [disabled]="!!busy()"
                          (click)="toggle(s)"
                        >
                          <mc-icon [name]="s.enabled ? 'pause' : 'play'" [size]="13" />
                          {{ s.enabled ? ('Pause' | t) : ('Resume' | t) }}
                        </button>
                      }
                      <button
                        class="btn ghost small"
                        type="button"
                        [disabled]="!!busy()"
                        (click)="runNow(s)"
                      >
                        <mc-icon name="send" [size]="13" /> {{ 'Send now' | t }}
                      </button>
                      <button
                        class="btn ghost small"
                        type="button"
                        [disabled]="!!busy()"
                        (click)="confirming.set(s.id)"
                      >
                        <mc-icon name="trash" [size]="13" /> {{ 'Remove…' | t }}
                      </button>
                    </div>
                  }
                </li>
              }
            </ul>
          } @else {
            <p class="muted small">{{ 'No scheduled prompts yet.' | t }}</p>
          }
        } @else if (!error()) {
          <p class="muted small">{{ 'Loading…' | t }}</p>
        }
      }
    </mc-sheet>
  `,
  styles: [
    `
      .pick {
        appearance: none;
        display: inline-flex;
        align-items: center;
        gap: 0.3rem;
        min-height: 32px;
        padding: 0.1rem 0.55rem;
        border-radius: 0.5rem;
        border: 1px solid var(--border-strong);
        background: var(--panel);
        color: var(--text);
        font: inherit;
        font-size: 0.78rem;
        white-space: nowrap;
        cursor: pointer;
      }
      .pick:focus-visible {
        outline: 2px solid var(--focus);
        outline-offset: 1px;
      }
      .pick mc-icon {
        color: var(--accent-text);
      }
      .pick.warn {
        border-color: var(--amber-border);
        color: var(--amber);
      }
      .pick.warn mc-icon {
        color: var(--amber);
      }
      .pick.off,
      .pick.off mc-icon {
        color: var(--muted);
      }
      .head {
        display: flex;
        align-items: flex-start;
        justify-content: space-between;
        gap: 0.75rem;
        margin-bottom: 0.6rem;
      }
      .lead {
        margin: 0;
      }
      .head .btn {
        flex: 0 0 auto;
      }
      .list {
        list-style: none;
        margin: 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .item {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        padding: 0.6rem 0.75rem;
        border: 1px solid var(--border);
        border-radius: 0.5rem;
      }
      .item.off {
        opacity: 0.75;
      }
      .item p {
        margin: 0;
      }
      .prompt {
        white-space: pre-wrap;
        overflow-wrap: anywhere;
        display: -webkit-box;
        -webkit-line-clamp: 3;
        line-clamp: 3;
        -webkit-box-orient: vertical;
        overflow: hidden;
      }
      .meta {
        display: flex;
        flex-wrap: wrap;
        gap: 0.2rem 0.6rem;
      }
      .repeat {
        font-weight: 500;
      }
      .state {
        color: var(--muted);
      }
      .state.warn {
        color: var(--amber);
      }
      .last {
        color: var(--muted);
        overflow-wrap: anywhere;
      }
      .last.bad {
        color: var(--red);
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.35rem;
      }
    `,
  ],
})
export class SessionSchedulesComponent {
  readonly session = input.required<SessionSummary>();

  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);
  private readonly notices = inject(NoticeService);
  private readonly clock = inject(NowService);
  private readonly ctx = inject(SessionContext, { optional: true });
  private readonly machine = inject(MachineContext, { optional: true });

  protected readonly opened = signal(false);
  protected readonly mode = signal<'list' | 'form'>('list');
  protected readonly list = signal<ScheduledPrompt[] | null>(null);
  protected readonly draft = signal<ScheduleDraft>({ prompt: '' });
  protected readonly editingId = signal<string | null>(null);
  /** The form came straight from the composer: done, it closes. */
  private fromComposer = false;
  /** What the composer handed over (its draft goes once that is kept). */
  private handed = '';
  protected readonly busy = signal<string | null>(null);
  protected readonly error = signal('');
  protected readonly confirming = signal<string | null>(null);

  protected readonly title = computed(() =>
    this.mode() === 'form'
      ? this.editingId()
        ? tr('Edit scheduled prompt')
        : tr('Schedule a prompt')
      : tr('Scheduled prompts'),
  );

  protected readonly chip = computed(() => {
    const sc = this.session().scheduled;
    return sc ? scheduledChip(sc, this.clock.now()) : null;
  });

  /** Its summary as text: read again when it changes, not on every diff. */
  private readonly summaryKey = computed(() => JSON.stringify(this.session().scheduled ?? null));

  constructor() {
    // The composer's *Schedule…*: the form, with its draft.
    effect(() => {
      const want = this.ctx?.scheduling();
      if (!want) return;
      untracked(() => {
        // Taken: a later instance must not open it again.
        this.ctx?.scheduling.set(null);
        this.fromComposer = true;
        this.handed = want.prompt;
        this.openForm(null, want.prompt.trim() ? want.prompt : '');
      });
    });
    // Read again: a frame for this session, or its summary changed.
    const sub = this.realtime.schedules$.subscribe((f) => {
      if (f.session === this.session().id && this.opened()) void this.load();
    });
    effect(() => {
      this.summaryKey();
      if (untracked(this.opened)) void untracked(() => this.load());
    });
    // Another computer's frames for its schedules don't come here.
    const timer = this.machine
      ? setInterval(() => {
          if (this.opened() && this.mode() === 'list') void this.load();
        }, REMOTE_EVERY_MS)
      : null;
    inject(DestroyRef).onDestroy(() => {
      sub.unsubscribe();
      if (timer) clearInterval(timer);
    });
  }

  protected repeatLine(s: ScheduledPrompt): string {
    return s.repeat.kind === 'once' && s.nextAt === undefined && s.last
      ? tr('Once, {when}', { when: momentText(s.last.due, this.clock.now()) })
      : repeatText(s.repeat);
  }

  protected stateLine(s: ScheduledPrompt): string {
    return stateText(s, this.clock.now());
  }

  protected lastLine(s: ScheduledPrompt): string {
    const l = s.last;
    if (!l) return '';
    return `${lastText(s)} · ${momentText(l.at, this.clock.now())}`;
  }

  protected openList(): void {
    this.fromComposer = false;
    this.handed = '';
    this.mode.set('list');
    this.error.set('');
    this.opened.set(true);
    void this.load();
  }

  /** The form: a new one (from `prompt`), or `s` to change. */
  protected openForm(s: ScheduledPrompt | null, prompt = ''): void {
    this.error.set('');
    this.editingId.set(s?.id ?? null);
    this.draft.set(s ? { prompt: s.prompt, repeat: s.repeat } : { prompt });
    this.mode.set('form');
    this.opened.set(true);
  }

  protected close(): void {
    this.opened.set(false);
    this.confirming.set(null);
    this.fromComposer = false;
    this.handed = '';
  }

  /** Back from the form: to the list, or closed when the composer opened it. */
  protected afterForm(): void {
    if (this.fromComposer) {
      this.close();
      return;
    }
    this.mode.set('list');
    void this.load();
  }

  private async load(): Promise<void> {
    try {
      const v = await this.api.getSchedules(this.session().id);
      this.list.set(v.schedules);
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }

  protected async save(e: { prompt: string; repeat: Repeat }): Promise<void> {
    const id = this.editingId();
    await this.act('save', async () => {
      const s = id
        ? await this.api.updateSchedule(this.session().id, id, {
            prompt: e.prompt,
            repeat: e.repeat,
          })
        : await this.api.createSchedule(this.session().id, e.prompt, e.repeat);
      this.notices.success(
        s.nextAt !== undefined
          ? tr('Scheduled: it sends {when}.', { when: momentText(s.nextAt, this.clock.now()) })
          : tr('Scheduled.'),
      );
      // From the composer: its draft goes, and so does the sheet.
      // Otherwise the list, with it.
      if (this.fromComposer) {
        if (!id && this.handed.trim()) {
          this.ctx?.scheduled.set({ prompt: this.handed, at: Date.now() });
        }
        this.close();
      } else {
        this.mode.set('list');
      }
    });
    if (this.opened()) void this.load();
  }

  protected async toggle(s: ScheduledPrompt): Promise<void> {
    await this.act(s.id, async () => {
      await this.api.updateSchedule(this.session().id, s.id, { enabled: !s.enabled });
    });
    void this.load();
  }

  protected async runNow(s: ScheduledPrompt): Promise<void> {
    await this.act(s.id, async () => {
      const after = await this.api.runSchedule(this.session().id, s.id);
      if (after.last?.outcome === 'failed') {
        this.error.set(lastText(after));
      } else {
        this.notices.success(tr('Sent now.'));
      }
    });
    void this.load();
  }

  protected async remove(s: ScheduledPrompt): Promise<void> {
    await this.act(s.id, async () => {
      const v = await this.api.deleteSchedule(this.session().id, s.id);
      this.list.set(v.schedules);
      this.confirming.set(null);
      this.notices.success(tr('Scheduled prompt removed'));
    });
  }

  private async act(key: string, fn: () => Promise<void>): Promise<void> {
    this.busy.set(key);
    this.error.set('');
    try {
      await fn();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(null);
    }
  }
}
