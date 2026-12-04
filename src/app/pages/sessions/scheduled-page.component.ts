import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineScopes } from '../../core/machine-scope';
import { MachinesService } from '../../core/machines.service';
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
  stateText,
} from '../../core/schedules';
import { sessionLink } from '../../core/session-links';
import { ChipComponent } from '../../shared/chip.component';
import { IconComponent } from '../../shared/icon.component';
import { SheetComponent } from '../../shared/sheet.component';
import { sessionName } from '../../shared/util';
import { ScheduleDraft, ScheduleFormComponent } from '../session-detail/schedule-form.component';
import { SessionsHeadComponent } from './sessions-head.component';

/** How often the other computers' lists are read again while this shows
 * (their `schedules` frames don't come here). */
const REMOTE_EVERY_MS = 10_000;

/** One scheduled prompt, with where it is kept. */
interface Row {
  s: ScheduledPrompt;
  /** The computer that keeps and sends it (null: this one). */
  machine: string | null;
  machineName: string;
  /** Its session, as the lists name it. */
  name: string;
  project: string;
  api: ApiService;
}

type GroupKey = 'due' | 'next' | 'paused' | 'done';

interface Group {
  key: GroupKey;
  label: string;
  rows: Row[];
}

/** A session a new prompt can be for. */
interface Choice {
  key: string;
  id: string;
  machine: string | null;
  label: string;
}

/** One computer's list. */
interface Source {
  list: ScheduledPrompt[] | null;
  error: string;
}

/**
 * *Sessions › Scheduled* (`/scheduled`; `claude::schedule`, Help › Schedule
 * a prompt): every scheduled prompt, of every session, on this computer
 * and on the paired computers whose sessions show here — what it sends,
 * to which session, when (*Next today 16:05*, *Due: waiting for the
 * session’s turn to end*), how its last run went — in four groups: due,
 * coming up, paused, finished. Each one can be edited, paused or resumed,
 * sent now and removed; *New schedule* picks a session first. Read again on
 * every `{t:'schedules'}` frame and reconnect, and, for the other
 * computers (through their proxy: `view` to read, `control` to change),
 * every few seconds while it shows.
 */
@Component({
  selector: 'mc-scheduled-page',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    ChipComponent,
    IconComponent,
    RouterLink,
    ScheduleFormComponent,
    SessionsHeadComponent,
    SheetComponent,
    TPipe,
  ],
  template: `
    <div class="page narrow">
      <mc-sessions-head />
      <div class="head">
        <p class="muted small lead">
          {{
            'Prompts Mother Claude sends your sessions by itself, at their time — here and on your other computers. No tokens until then.'
              | t
          }}
        </p>
        <button class="btn small" type="button" data-act="new" (click)="openNew()">
          <mc-icon name="plus" [size]="14" /> {{ 'New schedule' | t }}
        </button>
      </div>

      @for (e of errors(); track e) {
        <p class="error-text small" role="alert">{{ e }}</p>
      }

      @if (loaded()) {
        @for (g of groups(); track g.key) {
          <section class="group" [attr.data-group]="g.key">
            <h2 class="gh">
              {{ g.label }} <span class="muted count">{{ g.rows.length }}</span>
            </h2>
            <ul class="list">
              @for (r of g.rows; track r.machine + '/' + r.s.id) {
                <li
                  class="item"
                  data-nav-item
                  [attr.data-id]="r.s.id"
                  [class.off]="g.key === 'paused' || g.key === 'done'"
                >
                  <div class="top">
                    <a class="sname" data-nav-open [routerLink]="link(r)">{{ r.name }}</a>
                    @if (r.machine) {
                      <mc-chip icon="monitor">{{ r.machineName }}</mc-chip>
                    }
                    @if (r.project && r.project !== r.name) {
                      <span class="muted small proj">{{ r.project }}</span>
                    }
                  </div>
                  <p class="prompt">{{ r.s.prompt }}</p>
                  <p class="small meta">
                    <span class="repeat">{{ repeatLine(r.s) }}</span>
                    <span class="state" [class.warn]="!!r.s.waiting">{{ stateLine(r.s) }}</span>
                  </p>
                  @if (r.s.last) {
                    <p
                      class="small last"
                      [class.bad]="r.s.last.outcome === 'failed' || r.s.last.outcome === 'missed'"
                    >
                      {{ lastLine(r.s) }}
                    </p>
                  }
                  @if (confirming() === key(r)) {
                    <div class="acts">
                      <span class="small">{{ 'Remove this scheduled prompt?' | t }}</span>
                      <button
                        class="btn danger small"
                        type="button"
                        data-act="remove"
                        [disabled]="!!busy()"
                        (click)="remove(r)"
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
                        data-act="edit"
                        [disabled]="!!busy() || !canAct()"
                        (click)="openEdit(r)"
                      >
                        <mc-icon name="edit" [size]="13" /> {{ 'Edit' | t }}
                      </button>
                      @if (r.s.nextAt !== undefined) {
                        <button
                          class="btn ghost small"
                          type="button"
                          data-act="toggle"
                          [disabled]="!!busy() || !canAct()"
                          (click)="toggle(r)"
                        >
                          <mc-icon [name]="r.s.enabled ? 'pause' : 'play'" [size]="13" />
                          {{ r.s.enabled ? ('Pause' | t) : ('Resume' | t) }}
                        </button>
                      }
                      <button
                        class="btn ghost small"
                        type="button"
                        data-act="run"
                        [disabled]="!!busy() || !canAct()"
                        (click)="runNow(r)"
                      >
                        <mc-icon name="send" [size]="13" /> {{ 'Send now' | t }}
                      </button>
                      <button
                        class="btn ghost small"
                        type="button"
                        data-act="ask-remove"
                        [disabled]="!!busy() || !canAct()"
                        (click)="confirming.set(key(r))"
                      >
                        <mc-icon name="trash" [size]="13" /> {{ 'Remove…' | t }}
                      </button>
                    </div>
                  }
                </li>
              }
            </ul>
          </section>
        } @empty {
          <div class="empty">
            <mc-icon name="clock" [size]="22" />
            <p>{{ 'No scheduled prompts yet.' | t }}</p>
            <p class="muted small">
              {{
                'Schedule one here, or from a session: the clock beside Send keeps what you typed for later — once, every day, on chosen days, or by cron.'
                  | t
              }}
            </p>
          </div>
        }
      } @else if (!errors().length) {
        <p class="muted small">{{ 'Loading…' | t }}</p>
      }
    </div>

    <mc-sheet [open]="sheet() !== null" [title]="sheetTitle()" (closed)="closeSheet()">
      @if (sheet(); as sh) {
        @if (sh.kind === 'new' && !sh.row) {
          <label class="field">
            <span class="field-label">{{ 'Session' | t }}</span>
            <select
              data-field="session"
              [value]="choiceKey()"
              (change)="choiceKey.set($any($event.target).value)"
            >
              <option value="" disabled>{{ 'Choose a session…' | t }}</option>
              @for (c of choices(); track c.key) {
                <option [value]="c.key">{{ c.label }}</option>
              }
            </select>
          </label>
          @if (!choices().length) {
            <p class="muted small">{{ 'No session to schedule a prompt for.' | t }}</p>
          }
        }
        @if (formSession(); as f) {
          <mc-schedule-form
            [session]="f.id"
            [api]="f.api"
            [draft]="draft()"
            [editing]="sh.kind === 'edit'"
            [saving]="busy() === 'save'"
            (save)="save($event)"
            (cancelled)="closeSheet()"
          />
        }
        @if (sheetError()) {
          <p class="error-text small" role="alert">{{ sheetError() }}</p>
        }
      }
    </mc-sheet>
  `,
  styles: [
    `
      .head {
        display: flex;
        align-items: flex-start;
        justify-content: space-between;
        gap: 0.75rem;
        margin: 0.75rem 0 0.5rem;
      }
      .lead {
        margin: 0;
      }
      .head .btn {
        flex: 0 0 auto;
      }
      .group {
        margin-top: 1rem;
      }
      .gh {
        margin: 0 0 0.45rem;
        font-size: 0.85rem;
        font-weight: 600;
        text-transform: none;
      }
      .count {
        font-weight: 400;
        margin-left: 0.25rem;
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
        background: var(--panel);
      }
      .item.off {
        opacity: 0.8;
      }
      .item p {
        margin: 0;
      }
      .top {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.25rem 0.5rem;
        min-width: 0;
      }
      .sname {
        font-weight: 600;
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .proj {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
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
      .empty {
        margin-top: 2rem;
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 0.35rem;
        text-align: center;
        color: var(--muted);
      }
      .empty p {
        margin: 0;
        max-width: 32rem;
      }
      .field {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        margin-bottom: 0.75rem;
      }
    `,
  ],
})
export class ScheduledPageComponent {
  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);
  private readonly scopes = inject(MachineScopes);
  private readonly machines = inject(MachinesService);
  private readonly notices = inject(NoticeService);
  private readonly clock = inject(NowService);

  /** This computer's list, and each other computer's (by id). */
  private readonly local = signal<Source>({ list: null, error: '' });
  private readonly remote = signal<ReadonlyMap<string, Source>>(new Map());

  protected readonly busy = signal<string | null>(null);
  protected readonly confirming = signal<string | null>(null);
  protected readonly canAct = this.realtime.canAct;

  /** The sheet: a new one (its session chosen first), or one to change. */
  protected readonly sheet = signal<{ kind: 'new' | 'edit'; row: Row | null } | null>(null);
  protected readonly draft = signal<ScheduleDraft>({ prompt: '' });
  protected readonly choiceKey = signal('');
  protected readonly sheetError = signal('');

  /** The other computers whose sessions show here and that are online. */
  private readonly others = computed(() =>
    [...this.realtime.remote()]
      .filter(([, m]) => m.online && m.sessions.size > 0)
      .map(([id]) => id)
      .sort(),
  );
  private readonly othersKey = computed(() => this.others().join(','));

  protected readonly loaded = computed(() => this.local().list !== null);

  protected readonly errors = computed(() => {
    const out: string[] = [];
    if (this.local().error) out.push(this.local().error);
    for (const [id, src] of this.remote()) {
      if (src.error) {
        out.push(tr('{name}: {why}', { name: this.machines.nameOf(id), why: src.error }));
      }
    }
    return out;
  });

  private readonly rows = computed<Row[]>(() => {
    const out: Row[] = [];
    const here = new Map(this.realtime.sessions().map((s) => [s.id, s]));
    for (const s of this.local().list ?? []) {
      out.push(this.row(s, null, here.get(s.session)));
    }
    const remote = this.realtime.remote();
    for (const [machine, src] of this.remote()) {
      const shown = remote.get(machine)?.sessions;
      for (const s of src.list ?? []) {
        // Only the sessions this computer shows of it (its choice).
        const summary = shown?.get(s.session);
        if (summary) out.push(this.row(s, machine, summary));
      }
    }
    return out;
  });

  protected readonly groups = computed<Group[]>(() => {
    const by: Record<GroupKey, Row[]> = { due: [], next: [], paused: [], done: [] };
    for (const r of this.rows()) {
      const s = r.s;
      if (s.waiting) by.due.push(r);
      else if (s.nextAt === undefined) by.done.push(r);
      else if (!s.enabled) by.paused.push(r);
      else by.next.push(r);
    }
    const soonest = (a: Row, b: Row) => (a.s.nextAt ?? 0) - (b.s.nextAt ?? 0);
    by.next.sort(soonest);
    by.paused.sort(soonest);
    by.due.sort((a, b) => (a.s.waiting?.since ?? 0) - (b.s.waiting?.since ?? 0));
    by.done.sort((a, b) => (b.s.last?.at ?? b.s.createdAt) - (a.s.last?.at ?? a.s.createdAt));
    const labels: Record<GroupKey, string> = {
      due: tr('Due now'),
      next: tr('Coming up'),
      paused: tr('Paused'),
      done: tr('Finished'),
    };
    return (['due', 'next', 'paused', 'done'] as GroupKey[])
      .filter((k) => by[k].length)
      .map((key) => ({ key, label: labels[key], rows: by[key] }));
  });

  /** The sessions a new prompt can be for: this computer's, then each
   * other's that show here; running ones first. */
  protected readonly choices = computed<Choice[]>(() => {
    const pick = (list: Iterable<SessionSummary>, machine: string | null): Choice[] =>
      [...list]
        .filter((s) => !s.livesOn)
        .sort(
          (a, b) =>
            Number(b.live) - Number(a.live) || (b.lastActivityAt ?? 0) - (a.lastActivityAt ?? 0),
        )
        .map((s) => ({
          key: `${machine ?? ''}/${s.id}`,
          id: s.id,
          machine,
          label: machine
            ? `${sessionName(s)} · ${this.machines.nameOf(machine)}`
            : `${sessionName(s)} · ${s.projectName}`,
        }));
    const out = pick(this.realtime.sessions(), null);
    for (const [machine, m] of this.realtime.remote()) {
      if (m.online) out.push(...pick(m.sessions.values(), machine));
    }
    return out;
  });

  /** The session the form schedules for, and the API of its computer. */
  protected readonly formSession = computed(() => {
    const sh = this.sheet();
    if (!sh) return null;
    if (sh.row) return { id: sh.row.s.session, api: sh.row.api };
    const c = this.choices().find((x) => x.key === this.choiceKey());
    return c ? { id: c.id, api: this.apiOf(c.machine) } : null;
  });

  protected readonly sheetTitle = computed(() =>
    this.sheet()?.kind === 'edit' ? tr('Edit scheduled prompt') : tr('Schedule a prompt'),
  );

  constructor() {
    void this.loadLocal();
    const subs = [
      this.realtime.schedules$.subscribe(() => void this.loadLocal()),
      this.realtime.refetch$.subscribe(() => {
        void this.loadLocal();
        for (const id of this.others()) void this.loadRemote(id);
      }),
    ];
    // A computer came online or went: read the ones there are.
    effect(() => {
      this.othersKey();
      untracked(() => {
        const ids = this.others();
        this.remote.update((m) => new Map([...m].filter(([id]) => ids.includes(id))));
        for (const id of ids) void this.loadRemote(id);
      });
    });
    const timer = setInterval(() => {
      for (const id of this.others()) void this.loadRemote(id);
    }, REMOTE_EVERY_MS);
    inject(DestroyRef).onDestroy(() => {
      for (const s of subs) s.unsubscribe();
      clearInterval(timer);
    });
  }

  protected key(r: Row): string {
    return `${r.machine ?? ''}/${r.s.id}`;
  }

  protected link(r: Row): string[] {
    return sessionLink(r.s.session, r.machine);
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
    return l ? `${lastText(s)} · ${momentText(l.at, this.clock.now())}` : '';
  }

  protected openNew(): void {
    this.sheetError.set('');
    this.draft.set({ prompt: '' });
    const first = this.choices().find((c) => !c.machine);
    this.choiceKey.set(first?.key ?? this.choices()[0]?.key ?? '');
    this.sheet.set({ kind: 'new', row: null });
  }

  protected openEdit(r: Row): void {
    this.sheetError.set('');
    this.draft.set({ prompt: r.s.prompt, repeat: r.s.repeat });
    this.sheet.set({ kind: 'edit', row: r });
  }

  protected closeSheet(): void {
    if (this.busy() === 'save') return;
    this.sheet.set(null);
  }

  protected async save(e: { prompt: string; repeat: Repeat }): Promise<void> {
    const sh = this.sheet();
    const target = this.formSession();
    if (!sh || !target || this.busy()) return;
    const machine = sh.row ? sh.row.machine : this.choiceMachine();
    this.busy.set('save');
    this.sheetError.set('');
    try {
      const s = sh.row
        ? await target.api.updateSchedule(target.id, sh.row.s.id, {
            prompt: e.prompt,
            repeat: e.repeat,
          })
        : await target.api.createSchedule(target.id, e.prompt, e.repeat);
      this.notices.success(
        s.nextAt !== undefined
          ? tr('Scheduled: it sends {when}.', { when: momentText(s.nextAt, this.clock.now()) })
          : tr('Scheduled.'),
      );
      this.sheet.set(null);
      void this.reload(machine);
    } catch (err) {
      this.sheetError.set(describeError(err).text);
    } finally {
      this.busy.set(null);
    }
  }

  protected async toggle(r: Row): Promise<void> {
    await this.act(r, async () => {
      await r.api.updateSchedule(r.s.session, r.s.id, { enabled: !r.s.enabled });
      this.notices.success(r.s.enabled ? tr('Paused.') : tr('Resumed.'));
    });
  }

  protected async runNow(r: Row): Promise<void> {
    await this.act(r, async () => {
      const after = await r.api.runSchedule(r.s.session, r.s.id);
      if (after.last?.outcome === 'failed') this.notices.warn(lastText(after));
      else this.notices.success(tr('Sent now.'));
    });
  }

  protected async remove(r: Row): Promise<void> {
    await this.act(r, async () => {
      await r.api.deleteSchedule(r.s.session, r.s.id);
      this.confirming.set(null);
      this.notices.success(tr('Scheduled prompt removed'));
    });
  }

  private async act(r: Row, fn: () => Promise<void>): Promise<void> {
    if (this.busy()) return;
    this.busy.set(this.key(r));
    try {
      await fn();
    } catch (e) {
      this.notices.error(e);
    } finally {
      this.busy.set(null);
      void this.reload(r.machine);
    }
  }

  private choiceMachine(): string | null {
    return this.choices().find((c) => c.key === this.choiceKey())?.machine ?? null;
  }

  private apiOf(machine: string | null): ApiService {
    return machine ? this.scopes.api(machine) : this.api;
  }

  private row(s: ScheduledPrompt, machine: string | null, summary?: SessionSummary): Row {
    return {
      s,
      machine,
      machineName: machine ? this.machines.nameOf(machine) : '',
      name: summary ? sessionName(summary) : s.sessionName || s.session.slice(0, 8),
      project: summary?.projectName ?? s.projectName ?? '',
      api: this.apiOf(machine),
    };
  }

  private reload(machine: string | null): Promise<void> {
    return machine ? this.loadRemote(machine) : this.loadLocal();
  }

  private async loadLocal(): Promise<void> {
    try {
      const v = await this.api.getAllSchedules();
      this.local.set({ list: v.schedules, error: '' });
    } catch (e) {
      this.local.update((x) => ({ list: x.list, error: describeError(e).text }));
    }
  }

  private async loadRemote(machine: string): Promise<void> {
    try {
      const v = await this.scopes.api(machine).getAllSchedules();
      this.remote.update((m) => new Map(m).set(machine, { list: v.schedules, error: '' }));
    } catch (e) {
      // An older Mother Claude there doesn't let this list through: nothing
      // to show (without `view`, none of its sessions show here either).
      const status = (e as { status?: number }).status;
      const old = status === 404 || status === 403;
      this.remote.update((m) =>
        new Map(m).set(machine, {
          list: m.get(machine)?.list ?? null,
          error: old ? '' : describeError(e).text,
        }),
      );
    }
  }
}
