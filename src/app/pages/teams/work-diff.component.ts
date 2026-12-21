import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { DiffFile, DiffQuery, FILE_CHANGE_LABELS, WorkDiff, shortCommit } from '../../core/teams';
import { DiffViewComponent } from '../../shared/diff-view.component';
import { UnifiedRow, parseUnifiedDiff } from '../../shared/diff';

/** One file's patch, as read. */
interface Patch {
  loading: boolean;
  error: string;
  rows: UnifiedRow[];
  /** It was cut at the budget. */
  cut: boolean;
}

/**
 * What a task's work changed, as Mother Claude recorded it — or a goal's
 * whole change, from where its plan was approved to the tip of the team's
 * branch: nothing is read until it is asked for; then the summary (the
 * files, the lines, the commits), and a file's patch once that file is
 * opened. A task with a verdict may show what changed since the last one
 * instead. Each summary read is told (`read`): a verdict names the commit
 * it ended at.
 */
@Component({
  selector: 'mc-work-diff',
  imports: [DiffViewComponent, TPipe],
  template: `
    <div class="field-label">{{ 'What it changed' | t }}</div>
    @if (!diff() && !loading() && !error()) {
      <button class="btn small" type="button" (click)="load()">
        {{ 'Show what it changed' | t }}
      </button>
    }
    @if (reviewed() && (diff() || error())) {
      <div class="segmented since" role="group" [attr.aria-label]="'Changes since' | t">
        <button type="button" [attr.aria-pressed]="!sinceReview()" (click)="since(false)">
          {{ 'Since it started' | t }}
        </button>
        <button type="button" [attr.aria-pressed]="sinceReview()" (click)="since(true)">
          {{ 'Since the last verdict' | t }}
        </button>
      </div>
    }
    @if (loading()) {
      <p class="small muted">{{ 'Reading…' | t }}</p>
    } @else if (error()) {
      <p class="notice error small" role="alert">
        {{ error() }}
        <button class="link" type="button" (click)="load()">{{ 'Try again' | t }}</button>
      </p>
    } @else if (diff(); as d) {
      @if (!d.git) {
        <div class="mono small wrap">{{ (d.changedFiles ?? []).join(', ') }}</div>
      } @else {
        <div class="small summary">
          <span>{{ filesLine(d) }}</span>{{ ' ' }} <span class="add">+{{ d.added ?? 0 }}</span
          >{{ ' ' }} <span class="del">−{{ d.removed ?? 0 }}</span
          >{{ ' ' }}
          <span class="muted">{{
            d.commits === 1 ? ('1 commit' | t) : ('{n} commits' | t: { n: d.commits ?? 0 })
          }}</span>{{ ' ' }}
          <span class="mono faint">{{ short(d.base) }}..{{ short(d.head) }}</span>
          @if (d.computer) {
            {{ ' ' }}<span class="muted">{{ 'on {computer}' | t: { computer: d.computer } }}</span>
          }
        </div>
      }
      @for (n of d.notes ?? []; track $index) {
        <p class="small muted note">{{ n }}</p>
      }
      @if (d.git) {
        <ul class="files">
          @for (f of d.files ?? []; track f.path) {
            <li>
              <button
                class="file"
                type="button"
                [attr.aria-expanded]="opened().has(f.path)"
                (click)="toggle(f)"
              >
                <span class="badge">{{ changeLabel(f) }}</span>{{ ' ' }}
                <span class="mono path">{{ f.from ? f.from + ' → ' : '' }}{{ f.path }}</span>
                <span class="spacer"></span>
                @if (f.added !== undefined) {
                  {{ ' ' }}<span class="add">+{{ f.added }}</span
                  >{{ ' ' }}
                  <span class="del">−{{ f.removed ?? 0 }}</span>
                } @else {
                  {{ ' ' }}<span class="faint">{{ 'binary' | t }}</span>
                }
              </button>
              @if (opened().has(f.path)) {
                @if (patches()[f.path]; as p) {
                  @if (p.loading) {
                    <p class="small muted">{{ 'Reading…' | t }}</p>
                  } @else if (p.error) {
                    <p class="notice error small" role="alert">{{ p.error }}</p>
                  } @else if (p.rows.length) {
                    <mc-diff-view [rows]="p.rows" />
                    @if (p.cut) {
                      <p class="small muted">
                        {{
                          'Its patch is longer than Mother Claude sends: only its start is shown.'
                            | t
                        }}
                      </p>
                    }
                  } @else {
                    <p class="small muted">
                      {{ 'No lines to show (a binary file, or a mode change).' | t }}
                    </p>
                  }
                }
              }
            </li>
          } @empty {
            <li class="small muted">{{ 'It changed no file.' | t }}</li>
          }
        </ul>
      }
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .summary {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 0.4rem;
        margin: 0.25rem 0;
      }
      .since {
        margin: 0.25rem 0;
      }
      .note {
        margin: 0.2rem 0 0;
        overflow-wrap: anywhere;
      }
      .files {
        list-style: none;
        margin: 0.3rem 0 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
      }
      .file {
        display: flex;
        align-items: center;
        gap: 0.4rem;
        width: 100%;
        padding: 0.3rem 0.45rem;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        background: var(--panel);
        color: inherit;
        font: inherit;
        font-size: 0.8rem;
        cursor: pointer;
        text-align: left;
        min-width: 0;
      }
      .file:hover {
        border-color: var(--accent);
      }
      .path {
        overflow-wrap: anywhere;
        min-width: 0;
      }
      .add {
        color: var(--green);
      }
      .del {
        color: var(--red);
      }
      mc-diff-view {
        margin-top: 0.25rem;
      }
      .wrap {
        overflow-wrap: anywhere;
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: inherit;
        font: inherit;
        text-decoration: underline;
        cursor: pointer;
      }
    `,
  ],
})
export class WorkDiffComponent {
  private api = inject(ApiService);

  /** The team's id. */
  readonly team = input.required<string>();
  /** The task whose work it shows… */
  readonly task = input<number | undefined>(undefined);
  /** …or the goal whose whole change it shows. */
  readonly goal = input<number | undefined>(undefined);
  /** Changes when the work does (where it ended): what was read is read
   * again. */
  readonly version = input('');
  /** It has a verdict: what changed since the last one may be asked. */
  readonly reviewed = input(false);
  /** A summary was read and shown: where it ends is what was read. */
  readonly read = output<WorkDiff>();

  protected readonly diff = signal<WorkDiff | null>(null);
  protected readonly loading = signal(false);
  protected readonly error = signal('');
  protected readonly sinceReview = signal(false);
  /** The files whose patch is open, and each patch read. */
  protected readonly opened = signal<ReadonlySet<string>>(new Set());
  protected readonly patches = signal<Readonly<Record<string, Patch>>>({});
  /** What the answers being read are for: an older one is dropped. */
  private readonly key = computed(
    () => `${this.team()}|${this.task()}|${this.goal()}|${this.version()}|${this.sinceReview()}`,
  );
  private shown = false;

  constructor() {
    // Another task, or new work: start again, and read it again if it was
    // shown.
    effect(() => {
      this.key();
      untracked(() => {
        this.diff.set(null);
        this.error.set('');
        this.opened.set(new Set());
        this.patches.set({});
        if (this.shown) void this.load();
      });
    });
  }

  protected short(id: string | undefined): string {
    return shortCommit(id);
  }

  protected changeLabel(f: DiffFile): string {
    return tr(FILE_CHANGE_LABELS[f.change] ?? f.change);
  }

  protected filesLine(d: WorkDiff): string {
    const n = d.filesTotal ?? d.files?.length ?? 0;
    return n === 1 ? tr('1 file') : tr('{n} files', { n });
  }

  /** The goal's change, else the task's work (since its last verdict when
   * asked). */
  private fetch(extra: DiffQuery): Promise<WorkDiff> {
    const goal = this.goal();
    if (goal !== undefined) return this.api.getGoalDiff(this.team(), goal, extra);
    const q = { ...(this.sinceReview() ? { from: 'lastReview' as const } : {}), ...extra };
    return this.api.getTaskDiff(this.team(), this.task() ?? 0, q);
  }

  /** The summary: the files, the lines, the commits. */
  protected async load(): Promise<void> {
    const key = this.key();
    this.shown = true;
    this.loading.set(true);
    this.error.set('');
    try {
      const d = await this.fetch({ max: 0 });
      if (key === this.key()) {
        this.diff.set(d);
        this.read.emit(d);
      }
    } catch (e) {
      if (key === this.key()) this.error.set(describeError(e).text);
    } finally {
      if (key === this.key()) this.loading.set(false);
    }
  }

  protected since(on: boolean): void {
    if (on !== this.sinceReview()) this.sinceReview.set(on);
  }

  /** Open a file's patch (read once), or close it. */
  protected async toggle(f: DiffFile): Promise<void> {
    const open = new Set(this.opened());
    if (open.delete(f.path)) {
      this.opened.set(open);
      return;
    }
    open.add(f.path);
    this.opened.set(open);
    if (this.patches()[f.path]) return;
    const key = this.key();
    const set = (p: Patch) => {
      if (key === this.key()) this.patches.update((all) => ({ ...all, [f.path]: p }));
    };
    set({ loading: true, error: '', rows: [], cut: false });
    try {
      const d = await this.fetch({ file: f.path });
      const file = d.files?.find((x) => x.path === f.path);
      set({
        loading: false,
        error: '',
        rows: file?.patch ? parseUnifiedDiff(file.patch) : [],
        cut: !!file?.cut,
      });
    } catch (e) {
      set({ loading: false, error: describeError(e).text, rows: [], cut: false });
    }
  }
}
