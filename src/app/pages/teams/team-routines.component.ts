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
import { AuthService } from '../../core/auth.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { NowService } from '../../core/now.service';
import {
  ROUTINES_MAX,
  Routine,
  routineLastText,
  routineStateText,
  routineViews,
} from '../../core/routines';
import { repeatText } from '../../core/schedules';
import { DANGEROUS_MODES, TeamView } from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { RoutineHistoryComponent } from './routine-history.component';
import { RoutineSheetComponent } from './routine-sheet.component';

/**
 * The team page's routines (docs/TEAMS.md "Routines"): the tasks Mother
 * Claude files on the team's board on a schedule — what each files and for
 * whom, when, when next, and how its last run went (the task it filed a
 * tap away) — with *File now*, *Turn off* / *Turn on*, *Change* and
 * *Remove*, and *New routine*. It reads the routines whole (`GET
 * …/routines`) and again whenever the team's view says they changed. A
 * team with a role that runs without permission prompts keeps its routines
 * to the desktop and the devices with the dangerous right.
 */
@Component({
  selector: 'mc-team-routines',
  imports: [IconComponent, RoutineHistoryComponent, RoutineSheetComponent, TimeAgoComponent, TPipe],
  template: `
    <div class="head">
      <h2>{{ 'Routines' | t }}</h2>
      <span class="spacer"></span>
      <button
        class="btn small"
        type="button"
        name="new-routine"
        [disabled]="busy() || blocked() || full()"
        [title]="full() ? ('A team keeps 20 routines at most: remove one first.' | t) : ''"
        (click)="edit(null)"
      >
        <mc-icon name="plus" [size]="14" /> {{ 'New routine' | t }}
      </button>
    </div>
    @if (blocked()) {
      <p class="small warn-line" role="note">
        {{
          'A role of this team runs without permission prompts: only the desktop app, or a device you granted dangerous actions, may add, change or file its routines.'
            | t
        }}
      </p>
    }
    @if (error()) {
      <p class="notice error" role="alert">{{ error() }}</p>
    }
    @if (!list().length) {
      @if (loaded()) {
        <p class="muted small empty">
          {{
            'Nothing is filed on a schedule. A routine puts a task on the board at the times you choose (every Monday at 09:00: update the dependencies), with no tokens used until then.'
              | t
          }}
        </p>
      }
    } @else {
      <ul class="list">
        @for (r of list(); track r.id) {
          <li class="card routine" [class.off]="!r.enabled" [attr.data-routine]="r.id">
            <div class="top">
              <mc-icon name="clock" [size]="15" />
              <strong class="title">{{ r.task.title }}</strong>
              <span class="whom muted small">{{ whom(r) }}</span>
            </div>
            <div class="small when">
              <span>{{ repeatOf(r) }}</span>
              <span class="dot">·</span>
              <span class="state" [class.muted]="!r.enabled">{{ state(r) }}</span>
              @if (r.skipIfOpen) {
                <span class="dot">·</span>
                <span class="muted">{{ 'skipped while its last task is open' | t }}</span>
              }
            </div>
            @if (r.last; as l) {
              <div
                class="small last"
                [class.bad]="l.outcome === 'failed' || l.outcome === 'missed'"
                [attr.data-outcome]="l.outcome"
              >
                <span>{{ lastOf(r) }}</span>
                <span class="dot">·</span>
                <mc-time [ms]="l.at" />
                @if (l.task !== undefined && l.outcome !== 'missed') {
                  <button class="link" type="button" (click)="openTask.emit(l.task)">
                    {{ 'Open the task' | t }}
                  </button>
                }
              </div>
            }
            <div class="acts">
              <button
                class="btn small"
                type="button"
                data-act="file"
                [disabled]="busy() || blocked()"
                [title]="'Its task goes on the board now, whatever its time' | t"
                (click)="fileNow(r)"
              >
                <mc-icon name="play" [size]="13" /> {{ 'File now' | t }}
              </button>
              <button
                class="btn small ghost"
                type="button"
                data-act="toggle"
                [disabled]="busy() || blocked()"
                (click)="toggle(r)"
              >
                {{ r.enabled ? ('Turn off' | t) : ('Turn on' | t) }}
              </button>
              <button
                class="btn small ghost"
                type="button"
                data-act="edit"
                [disabled]="busy() || blocked()"
                (click)="edit(r)"
              >
                <mc-icon name="edit" [size]="13" /> {{ 'Change' | t }}
              </button>
              @if (r.runs || r.last) {
                <button
                  class="btn small ghost"
                  type="button"
                  data-act="history"
                  [attr.aria-expanded]="showing().has(r.id)"
                  (click)="toggleHistory(r)"
                >
                  {{ 'History' | t }}
                </button>
              }
              <button
                class="btn small ghost"
                type="button"
                data-act="remove"
                [disabled]="busy()"
                (click)="remove(r)"
              >
                {{ 'Remove' | t }}
              </button>
            </div>
            @if (showing().has(r.id)) {
              <mc-routine-history
                class="history"
                [team]="team().id"
                [routine]="r"
                (openTask)="openTask.emit($event)"
              />
            }
          </li>
        }
      </ul>
    }
    <mc-routine-sheet
      [team]="team()"
      [routine]="editing()"
      [open]="sheetOpen()"
      (saved)="saved($event)"
      (closed)="sheetOpen.set(false)"
    />
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .head {
        display: flex;
        align-items: center;
        gap: 0.5rem;
      }
      .head h2 {
        margin: 0;
      }
      .spacer {
        flex: 1 1 auto;
      }
      .empty {
        margin: 0.5rem 0 0;
      }
      .warn-line {
        margin: 0.5rem 0 0;
        color: var(--amber);
      }
      .list {
        margin: 0.6rem 0 0;
        padding: 0;
        list-style: none;
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }
      .routine {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        min-width: 0;
      }
      .routine.off {
        opacity: 0.75;
      }
      .top {
        display: flex;
        align-items: center;
        gap: 0.45rem;
        min-width: 0;
        flex-wrap: wrap;
      }
      .top mc-icon {
        color: var(--accent-text);
        flex: 0 0 auto;
      }
      .title {
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .when,
      .last {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.35rem;
      }
      .dot {
        color: var(--muted);
      }
      .last.bad {
        color: var(--amber);
      }
      .link {
        font: inherit;
        background: none;
        border: 0;
        padding: 0;
        color: var(--accent-text);
        cursor: pointer;
        text-decoration: underline;
      }
      .acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.35rem;
        margin-top: 0.15rem;
      }
    `,
  ],
})
export class TeamRoutinesComponent {
  private readonly api = inject(ApiService);
  private readonly auth = inject(AuthService);
  private readonly clock = inject(NowService);

  readonly team = input.required<TeamView>();
  /** Show a task a routine filed. */
  readonly openTask = output<number>();

  /** The routines, whole, in the order they were made. */
  protected readonly list = signal<Routine[]>([]);
  protected readonly loaded = signal(false);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly sheetOpen = signal(false);
  /** The routine the sheet changes (null: a new one). */
  protected readonly editing = signal<Routine | null>(null);
  /** The routines whose history is open, by id. */
  protected readonly showing = signal<ReadonlySet<string>>(new Set());

  /** Its routines are the dangerous right's (a role without permission
   * prompts), and this client lacks it. */
  protected readonly blocked = computed(
    () =>
      !this.auth.canDangerous() &&
      this.team().roles.some((r) => DANGEROUS_MODES.includes(r.permissionMode)),
  );
  protected readonly full = computed(() => this.list().length >= ROUTINES_MAX);

  /** What the team's view says of them: when it changes, they are read
   * again (none: nothing to read). */
  private readonly seen = computed(() => routineViews(this.team().routines));
  private readonly seenKey = computed(() => `${this.team().id}:${JSON.stringify(this.seen())}`);

  constructor() {
    effect(() => {
      this.seenKey();
      untracked(() => void this.load());
    });
  }

  private async load(): Promise<void> {
    if (!this.seen().length) {
      this.list.set([]);
      this.loaded.set(true);
      return;
    }
    try {
      const { routines } = await this.api.getRoutines(this.team().id);
      this.list.set(routines);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.loaded.set(true);
    }
  }

  /** For whom it files: a role, any role of a kind, or the lead to give. */
  protected whom(r: Routine): string {
    const { role, kind } = r.task;
    if (kind) return tr('for any {kind}', { kind });
    if (role) {
      const title = this.team().roles.find((x) => x.id === role)?.title ?? role;
      return tr('for {role}', { role: title });
    }
    return tr('the lead gives it');
  }

  protected repeatOf(r: Routine): string {
    return repeatText(r.repeat);
  }

  protected state(r: Routine): string {
    return routineStateText(r, this.clock.now());
  }

  protected lastOf(r: Routine): string {
    return routineLastText(r);
  }

  /** One routine, as the server kept it. */
  private put(r: Routine): void {
    this.list.update((list) =>
      list.some((x) => x.id === r.id) ? list.map((x) => (x.id === r.id ? r : x)) : [...list, r],
    );
  }

  private async act(fn: () => Promise<void>): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      await fn();
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  protected toggleHistory(r: Routine): void {
    this.showing.update((open) => {
      const next = new Set(open);
      if (!next.delete(r.id)) next.add(r.id);
      return next;
    });
  }

  protected edit(r: Routine | null): void {
    this.editing.set(r);
    this.sheetOpen.set(true);
  }

  protected saved(r: Routine): void {
    this.put(r);
    this.sheetOpen.set(false);
  }

  protected fileNow(r: Routine): void {
    void this.act(async () => {
      const filed = await this.api.runRoutine(this.team().id, r.id);
      if (filed.routine) this.put(filed.routine);
    });
  }

  protected toggle(r: Routine): void {
    void this.act(async () => {
      this.put(await this.api.updateRoutine(this.team().id, r.id, { enabled: !r.enabled }));
    });
  }

  protected remove(r: Routine): void {
    const ask = tr('Remove the routine “{title}”? The tasks it filed stay on the board.', {
      title: r.task.title,
    });
    if (!confirm(ask)) return;
    void this.act(async () => {
      this.list.set(await this.api.removeRoutine(this.team().id, r.id));
    });
  }
}
