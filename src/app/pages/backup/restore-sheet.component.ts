import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';

import { AccountsService } from '../../core/accounts.service';
import { ApiService } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import {
  ForceCounts,
  PRUNE_WARNING,
  backupErrorText,
  forceCounts,
  forceKinds,
  normalizeBackupIndex,
  ownSets,
  preselect,
  prunedOf,
  restoreLists,
} from '../../core/backup';
import { jobIdOf, normalizeJob, plural } from '../../core/data-jobs';
import { DataJobsService } from '../../core/data-jobs.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { BackupIndex, BackupSet, JobView } from '../../core/models';
import { DANGEROUS_REASON } from '../../core/move-data';
import { machineNoun } from '../../core/paths';
import { DataJobComponent } from '../../shared/data-job.component';
import { SheetComponent } from '../../shared/sheet.component';
import { BackupSessionsComponent } from './backup-sessions.component';
import { JobDetailsComponent } from './job-details.component';

/** Where the restore dialog is. */
export type RestoreStep = 'loading' | 'list' | 'confirm' | 'run' | 'error';

/**
 * Bring sessions back from a backup set (docs/BACKUP.md), from the desktop
 * or a paired phone (docs/ACCOUNTS.md §13.9). Choose
 * the set (one per directory: a token account's sessions are in the
 * Default's) and the account to restore into (the same by default); the
 * set's sessions are listed by title with how each compares (new ones
 * start selected) and
 * Claude Code's pruning warning next to those it would delete again. If any
 * selected one has it, the dialog says so before it starts. A folder's
 * trust comes back only when ticked (it needs the dangerous right).
 * Restoring writes only new files and can be undone.
 *
 * Force (the dangerous right, as deleting): the backup's copy also
 * replaces a session the account has that is not as the backup has it —
 * listed, each saying so — and a confirmation says how many and that the
 * account's copies are kept for undo, before it starts.
 */
@Component({
  selector: 'mc-restore-sheet',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [BackupSessionsComponent, DataJobComponent, JobDetailsComponent, SheetComponent, TPipe],
  template: `
    <mc-sheet [open]="!!account()" [title]="'Restore from a backup' | t" (closed)="closed.emit()">
      @if (account()) {
        @if (step() !== 'run') {
          <div class="pick">
            <label class="field">
              <span class="field-label">{{ 'Backup of' | t }}</span>
              <select [disabled]="busy()" (change)="pickSet($event)">
                @for (s of choosable(); track s.account) {
                  <option [value]="s.account" [selected]="s.account === setId()">
                    {{ s.name }}
                  </option>
                }
              </select>
            </label>
            <label class="field">
              <span class="field-label">{{ 'Restore into' | t }}</span>
              <select [disabled]="busy()" (change)="pickInto($event)">
                @for (a of intoOptions(); track a.id) {
                  <option [value]="a.id" [selected]="a.id === intoId()">{{ a.name }}</option>
                }
              </select>
            </label>
          </div>
        }

        @switch (step()) {
          @case ('loading') {
            <p class="muted small">{{ 'Opening the backup…' | t }}</p>
          }
          @case ('error') {
            <p class="notice error small" role="alert">{{ error() }}</p>
            <div class="row actions">
              <button class="btn" type="button" (click)="load()">{{ 'Try again' | t }}</button>
            </div>
          }
          @case ('list') {
            @if (index(); as ix) {
              <mc-backup-sessions
                mode="restore"
                [force]="forcing()"
                [sessions]="ix.sessions"
                [selected]="selected()"
                [all]="showAll()"
                [disabled]="busy()"
                (flip)="toggle($event)"
                (bulk)="bulk($event)"
                (expand)="showAll.set(true)"
              />
            }
            <label class="check">
              <input
                type="checkbox"
                [checked]="trust() && canDangerous()"
                [disabled]="busy() || !canDangerous()"
                (change)="trust.set($any($event.target).checked)"
              />
              <span>
                {{ 'Also trust their folders for {name}' | t: { name: intoName() } }}
                <span class="muted small hint-line">{{
                  'A trusted folder runs its project hooks and MCP servers without asking.' | t
                }}</span>
                @if (!canDangerous()) {
                  <span class="small hint-line blocked">{{ dangerousReason | t }}</span>
                }
              </span>
            </label>
            <label class="check force">
              <input
                type="checkbox"
                [checked]="forcing()"
                [disabled]="busy() || !canDangerous()"
                (change)="setForce($any($event.target).checked)"
              />
              <span>
                {{ 'Force: replace the copies {name} has' | t: { name: intoName() } }}
                <span class="muted small hint-line">{{
                  "The backup's copy also replaces a session {name} has that is not as the backup has it — newer there, or changed there. Its copies are kept for undo, for seven days; running sessions are skipped."
                    | t: { name: intoName() }
                }}</span>
                @if (!canDangerous()) {
                  <span class="small hint-line blocked">{{ dangerousReason | t }}</span>
                }
              </span>
            </label>
            @if (error()) {
              <p class="notice error small" role="alert">{{ error() }}</p>
            }
            <div class="row actions">
              <button
                class="btn"
                type="button"
                [class.primary]="!forcing()"
                [class.danger]="forcing()"
                [disabled]="!selected().size || busy()"
                (click)="restore()"
              >
                {{ restoreLabel() }}
              </button>
            </div>
          }
          @case ('confirm') {
            @if (forcing()) {
              <div class="notice warn small force-confirm" role="alert">
                <p>
                  <strong>{{ 'Force restore.' | t }}</strong>
                  @if (counts().replaced) {
                    {{ "The backup's copy replaces {name}'s copy of" | t: { name: intoName() } }}
                    <strong>{{ plural(counts().replaced, 'session') }}</strong>{{
                      kinds() ? ' (' + kinds() + ')' : ''
                    }}.
                  } @else {
                    {{
                      "None of the selected sessions has a copy in {name} that differs from the backup's."
                        | t: { name: intoName() }
                    }}
                  }
                  @if (counts().added) {
                    {{ addedText() }}
                  }
                </p>
                <p>
                  {{
                    'Sessions only in {name} stay as they are, and running ones are skipped. Its copies are kept for seven days: Undo puts them back.'
                      | t: { name: intoName() }
                  }}
                </p>
              </div>
            }
            @if (pruneCount()) {
              <div class="notice warn small" role="alert">
                <p>
                  <strong>{{ pruneCount() }}</strong>
                  {{
                    pruneCount() === 1
                      ? ('of the selected sessions is older than {name} keeps conversations.'
                        | t: { name: intoName() })
                      : ('of the selected sessions are older than {name} keeps conversations.'
                        | t: { name: intoName() })
                  }}
                  {{ pruneWarning | t }}
                </p>
                <p>
                  {{
                    pruneCount() === 1
                      ? ("Raise it in {name}'s settings.json first to keep it."
                        | t: { name: intoName() })
                      : ("Raise it in {name}'s settings.json first to keep them."
                        | t: { name: intoName() })
                  }}
                </p>
              </div>
            }
            @if (error()) {
              <p class="notice error small" role="alert">{{ error() }}</p>
            }
            <div class="row actions">
              <button
                class="btn"
                type="button"
                [class.primary]="!forcing()"
                [class.danger]="forcing()"
                [disabled]="busy()"
                (click)="start()"
              >
                {{
                  busy()
                    ? ('Starting…' | t)
                    : forcing()
                      ? ('Force restore' | t)
                      : ('Restore anyway' | t)
                }}
              </button>
              <button
                class="btn ghost"
                type="button"
                [disabled]="busy()"
                (click)="step.set('list')"
              >
                {{ 'Back' | t }}
              </button>
            </div>
          }
          @case ('run') {
            @if (job(); as j) {
              <mc-data-job [job]="j" (changed)="job.set($event)">
                <mc-job-details [job]="j" />
              </mc-data-job>
            }
            @if (error()) {
              <p class="notice error small" role="alert">{{ error() }}</p>
            }
            <div class="row actions">
              <button class="btn ghost" type="button" (click)="closed.emit()">
                {{ job()?.state === 'running' ? ('Close (it goes on)' | t) : ('Close' | t) }}
              </button>
            </div>
          }
        }
      }
    </mc-sheet>
  `,
  styles: [
    `
      .pick {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
        gap: 0.6rem;
        margin-bottom: 0.75rem;
      }
      .check {
        display: flex;
        align-items: flex-start;
        gap: 0.55rem;
        margin-top: 0.9rem;
        cursor: pointer;
      }
      .check input {
        margin-top: 0.2rem;
      }
      .hint-line {
        display: block;
      }
      .blocked {
        color: var(--amber);
      }
      .notice {
        margin: 0.75rem 0 0;
      }
      .notice p {
        margin: 0 0 0.4rem;
        line-height: 1.5;
      }
      .notice p:last-child {
        margin-bottom: 0;
      }
      .actions {
        margin-top: 0.9rem;
      }
    `,
  ],
})
export class RestoreSheetComponent {
  private api = inject(ApiService);
  private jobs = inject(DataJobsService);
  /** A folder's trust needs the dangerous right (docs/ACCOUNTS.md §13.9). */
  protected readonly canDangerous = inject(AuthService).canDangerous;
  protected readonly dangerousReason = DANGEROUS_REASON;
  private accounts = inject(AccountsService);
  private readonly hostOs = inject(AuthService).hostOs;
  /** The desktop's computer in a sentence: "Mac", "PC" (Vietnamese "máy
   * Mac", "máy PC"). */
  private readonly computer = computed(() => tr(machineNoun(this.hostOs())));

  /** The account whose set to restore from (null: closed). */
  readonly account = input<string | null>(null);
  /** Every account's set (those of their own that exist can be chosen). */
  readonly sets = input<BackupSet[]>([]);
  /** The account to restore into, when the opener chose it (a drop on an
   * account); else the set's own. */
  readonly into = input<string | null>(null);
  /** The sessions to start selected (those dropped), when they can be
   * restored; else the new ones. */
  readonly ids = input<readonly string[] | null>(null);
  readonly closed = output<void>();
  /** A restore started: its job id, for the page's list. */
  readonly started = output<string>();

  protected readonly step = signal<RestoreStep>('loading');
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly index = signal<BackupIndex | null>(null);
  protected readonly selected = signal<ReadonlySet<string>>(new Set());
  protected readonly trust = signal(false);
  /** A force restore (needs the dangerous right). */
  protected readonly force = signal(false);
  protected readonly forcing = computed(() => this.force() && this.canDangerous());
  protected readonly showAll = signal(false);
  protected readonly job = signal<JobView | null>(null);
  protected readonly setId = signal('');
  protected readonly intoId = signal('');
  private following?: AbortController;
  private loadSeq = 0;

  protected readonly pruneWarning = PRUNE_WARNING;
  protected readonly plural = plural;

  protected readonly choosable = computed(() => {
    const own = ownSets(this.sets());
    const list = own.filter((s) => s.exists);
    const cur = own.find((s) => s.account === this.setId());
    return cur && !list.includes(cur) ? [cur, ...list] : list;
  });
  /** Restoring needs a directory: a token account's is the Default's. */
  protected readonly intoOptions = computed(() =>
    this.accounts.list().filter((a) => a.kind === 'directory'),
  );
  protected readonly intoName = computed(
    () => this.accounts.byId(this.intoId())?.name ?? tr('the account'),
  );
  protected readonly pruneCount = computed(
    () => prunedOf(this.index()?.sessions ?? [], this.selected()).length,
  );
  /** What the selected sessions of a force restore are, counted. */
  protected readonly counts = computed<ForceCounts>(() =>
    forceCounts(this.index()?.sessions ?? [], this.selected()),
  );
  protected readonly kinds = computed(() => forceKinds(this.counts()));
  /** The button that starts it: "Restore 2 sessions", "Force restore 2
   * sessions…". */
  protected readonly restoreLabel = computed(() => {
    if (this.busy()) return tr('Starting…');
    const what = plural(this.selected().size, 'session');
    return this.forcing() ? tr('Force restore {what}…', { what }) : tr('Restore {what}', { what });
  });
  /** "1 session new to Work comes too." */
  protected readonly addedText = computed(() => {
    const n = this.counts().added;
    const name = this.intoName();
    return n === 1
      ? tr('{n} session new to {name} comes too.', { n, name })
      : tr('{n} sessions new to {name} come too.', { n, name });
  });

  constructor() {
    // Every opening starts over, with the set it was opened for.
    effect(() => {
      const id = this.account();
      untracked(() => {
        this.following?.abort();
        if (!id) return;
        this.setId.set(id);
        this.intoId.set(
          this.into() || (this.accounts.byId(id)?.kind === 'directory' ? id : 'default'),
        );
        this.trust.set(false);
        this.force.set(false);
        this.job.set(null);
        void this.load();
      });
    });
    inject(DestroyRef).onDestroy(() => this.following?.abort());
  }

  protected pickSet(e: Event): void {
    const id = (e.target as HTMLSelectElement).value;
    if (!id || id === this.setId()) return;
    this.setId.set(id);
    void this.load();
  }

  protected pickInto(e: Event): void {
    const id = (e.target as HTMLSelectElement).value;
    if (!id || id === this.intoId()) return;
    this.intoId.set(id);
    void this.load();
  }

  /** Force on or off: what is no longer offered is no longer selected. */
  protected setForce(on: boolean): void {
    this.force.set(on);
    const force = this.forcing();
    const offered = new Set(
      (this.index()?.sessions ?? []).filter((s) => restoreLists(s, force)).map((s) => s.id),
    );
    this.selected.update((prev) => new Set([...prev].filter((id) => offered.has(id))));
  }

  protected toggle(id: string): void {
    this.selected.update((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  protected bulk(e: { ids: string[]; on: boolean }): void {
    this.selected.update((prev) => {
      const next = new Set(prev);
      for (const id of e.ids) {
        if (e.on) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  }

  /** The set's index, compared with the account to restore into. */
  async load(): Promise<void> {
    const seq = ++this.loadSeq;
    this.step.set('loading');
    this.error.set('');
    this.index.set(null);
    this.showAll.set(false);
    try {
      const raw = await this.api.getBackupIndex(this.setId(), this.intoId());
      if (seq !== this.loadSeq) return;
      const ix = normalizeBackupIndex(raw);
      if (!ix) {
        throw new Error(
          tr('The {computer} sent a backup list this app could not read.', {
            computer: this.computer(),
          }),
        );
      }
      this.index.set(ix);
      // Those dropped on an account, when it can take them; else the new ones.
      const wanted = new Set(this.ids() ?? []);
      const dropped = ix.sessions.filter((s) => wanted.has(s.id) && restoreLists(s, false));
      this.selected.set(
        dropped.length ? new Set(dropped.map((s) => s.id)) : preselect(ix.sessions, 'restore'),
      );
      this.step.set('list');
    } catch (e) {
      if (seq !== this.loadSeq) return;
      this.error.set(backupErrorText(e));
      this.step.set('error');
    }
  }

  /** Restore, saying first what a force restore replaces, or when Claude
   * Code would prune some again. */
  protected restore(): void {
    if (!this.selected().size || this.busy()) return;
    if (this.forcing() || this.pruneCount() > 0) {
      this.step.set('confirm');
      return;
    }
    void this.start();
  }

  protected async start(): Promise<void> {
    const ids = [...this.selected()];
    if (!ids.length || this.busy()) return;
    this.busy.set(true);
    this.error.set('');
    let first: JobView | string;
    try {
      const res = await this.api.restoreBackup({
        account: this.setId(),
        ...(this.intoId() !== this.setId() ? { into: this.intoId() } : {}),
        ids,
        ...(this.trust() && this.canDangerous() ? { trust: true } : {}),
        ...(this.forcing() ? { force: true } : {}),
      });
      first = normalizeJob(res?.job) ?? jobIdOf(res?.job);
      if (!first) {
        throw new Error(
          tr('The {computer} sent no job for the restore.', { computer: this.computer() }),
        );
      }
    } catch (e) {
      this.busy.set(false);
      this.error.set(backupErrorText(e));
      if (this.step() === 'confirm') this.step.set('list');
      return;
    }
    this.busy.set(false);
    this.job.set(typeof first === 'string' ? null : first);
    this.step.set('run');
    this.started.emit(typeof first === 'string' ? first : first.id);
    this.following?.abort();
    const ctrl = new AbortController();
    this.following = ctrl;
    try {
      await this.jobs.follow(first, (j) => this.job.set(j), ctrl.signal);
    } catch (e) {
      if (!ctrl.signal.aborted) {
        this.error.set(tr("Can't follow it any more: {error}", { error: backupErrorText(e) }));
      }
    }
  }
}
