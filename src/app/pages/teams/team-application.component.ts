import {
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
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import {
  AppGoal,
  AppTask,
  AppTeam,
  TeamApplication,
  costWords,
  givenWords,
  moveWords,
  sessionsWords,
  sharedWords,
} from '../../core/application';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { RealtimeService } from '../../core/realtime.service';
import { TeamSlotView } from '../../core/team-links';
import { TeamView } from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { RoleToPause, TeamPauseSheetComponent, rolesToPause } from './team-pause-sheet.component';

/** One team of the application, or a part nobody works on yet. */
interface Row {
  key: string;
  title: string;
  /** The team shown on this page: the one that leads. */
  here: boolean;
  id?: string;
  label?: string;
  slot?: TeamSlotView;
  /** As the application's read has it, once that came. */
  at?: AppTeam;
}

/** A change to any of its teams reads it again, this long after it. */
const REFRESH_MS = 300;

/**
 * One application in view (docs/TEAMS.md), on the page of the team that
 * leads it: every team with its goals — how far each is, whose move it is —,
 * what the leading team has for it next and what that waits for, who is at
 * work and what it cost; and the parts its template names that nobody has
 * started. All of them pause, go on or stop at once from here. It is read
 * again whenever one of its teams changes.
 */
@Component({
  selector: 'mc-team-application',
  imports: [IconComponent, RouterLink, TPipe, TeamPauseSheetComponent, TimeAgoComponent],
  template: `
    @if (rows().length > 1) {
      <section data-link="leads" aria-labelledby="application">
        <div class="row top">
          <h2 id="application">{{ 'The application' | t }}</h2>
          @if (sum(); as s) {
            {{ ' ' }}<span class="muted small" [title]="app()?.estimateNote ?? ''">{{ s }}</span>
          }
          <span class="spacer"></span>
          <span class="acts">
            @if (heldTogether()) {
              <button
                class="btn small primary"
                type="button"
                name="go-on-all"
                [disabled]="busy()"
                (click)="goOn()"
              >
                <mc-icon name="play" [size]="13" /> {{ 'Continue all' | t }}
              </button>
            } @else if (mayPause()) {
              <button
                class="btn small"
                type="button"
                name="pause-all"
                [disabled]="busy()"
                [title]="'Each session of its teams pauses at a safe moment' | t"
                (click)="pause()"
              >
                <mc-icon name="pause" [size]="13" /> {{ 'Pause all' | t }}
              </button>
            }
            @if (runs()) {
              <button
                class="btn small"
                type="button"
                name="stop-all"
                [disabled]="busy()"
                (click)="stop()"
              >
                <mc-icon name="stop" [size]="13" /> {{ 'Stop all' | t }}
              </button>
            }
          </span>
        </div>
        @if (error()) {
          <p class="notice error small" role="alert">{{ error() }}</p>
        }
        <ul class="teams">
          @for (r of rows(); track r.key) {
            <li
              class="card item"
              [class.here]="r.here"
              [attr.data-team]="r.id ?? null"
              [attr.data-slot]="r.slot?.id ?? null"
            >
              <div class="row head">
                <strong class="name">{{ r.title }}</strong>{{ ' ' }}
                @if (r.here) {
                  <span class="badge">{{ 'leads' | t }}</span>
                } @else if (r.id) {
                  <a [routerLink]="['/teams', r.id]">{{ r.label }}</a>
                } @else {
                  <span class="badge">{{ 'not started' | t }}</span>
                }
                @if (r.at?.stopped) {
                  {{ ' ' }}<span class="badge warn">{{ 'stopped' | t }}</span>
                } @else if (r.at?.paused) {
                  {{ ' ' }}<span class="badge warn">{{ 'paused' | t }}</span>
                }
                <span class="spacer"></span>
                @if (r.at; as at) {
                  {{ ' ' }}<span class="muted small facts">{{ facts(at) }}</span>
                } @else if (r.slot && !r.id) {
                  <button
                    class="btn small"
                    type="button"
                    name="start-slot"
                    [disabled]="team().stopped"
                    (click)="start.emit(r.slot)"
                  >
                    {{ 'Start it' | t }}
                  </button>
                }
              </div>
              @if (!r.id && r.slot?.description) {
                <div class="small muted">{{ r.slot?.description }}</div>
              }
              @if (place(r); as p) {
                <div class="mono small muted wrap">{{ p }}</div>
              }
              @if (r.at; as at) {
                @for (g of at.goals; track g.id) {
                  <div class="goal" [attr.data-goal]="g.id">
                    <div class="row line">
                      @if (r.here) {
                        <button class="link" type="button" (click)="openGoal.emit(g.id)">
                          {{ g.title }}
                        </button>
                      } @else {
                        <a [routerLink]="['/teams', at.id]" [queryParams]="{ goal: g.id }">{{
                          g.title
                        }}</a>
                      }
                      @if (!r.here && g.task) {
                        {{ ' '
                        }}<button
                          class="badge about"
                          type="button"
                          [title]="'The task of this team it is' | t"
                          (click)="openTask.emit(g.task)"
                        >
                          #{{ g.task }}
                        </button>
                      }
                      @if (g.tasks) {
                        {{ ' '
                        }}<span class="muted small">{{
                          '{done} of {n} tasks done' | t: { done: g.done, n: g.tasks }
                        }}</span>
                      }
                    </div>
                    @if (g.next; as m) {
                      <div class="small move" [class.you]="m.who === 'user'">
                        {{ move(g) }}
                        @if (g.more) {
                          <span class="muted">{{ '(and {n} more)' | t: { n: g.more } }}</span>
                          {{ ' ' }}
                        }
                        <mc-time class="muted" [ms]="m.since" />
                      </div>
                    }
                    @if (g.shared; as s) {
                      <div class="small muted wrap">{{ shared(s) }}</div>
                    }
                  </div>
                }
                @for (t of upcoming(at); track t.id) {
                  <div class="small muted wrap" [attr.data-next]="t.id">{{ given(t) }}</div>
                }
                @if (!at.goals.length && !upcoming(at).length) {
                  <div class="small muted">{{ 'It has nothing to do now.' | t }}</div>
                }
              }
            </li>
          }
        </ul>
        <mc-team-pause-sheet
          [roles]="pauseAsk()"
          [whole]="true"
          [busy]="busy()"
          (confirmed)="confirmPause($event)"
          (closed)="pauseAsk.set(null)"
        />
      </section>
    }
  `,
  styles: [
    `
      :host {
        display: block;
      }
      .top,
      .head,
      .line {
        gap: 0.4rem;
        flex-wrap: wrap;
        align-items: center;
      }
      .top h2 {
        margin: 0;
      }
      .top {
        margin-bottom: 0.5rem;
      }
      .teams {
        list-style: none;
        margin: 0 0 1rem;
        padding: 0;
        display: grid;
        gap: 0.5rem;
      }
      .item {
        margin: 0;
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
        min-width: 0;
      }
      .item.here {
        border-left: 3px solid var(--accent);
      }
      .name,
      .wrap,
      .head a,
      .line a,
      .line .link {
        overflow-wrap: anywhere;
        min-width: 0;
      }
      .goal {
        display: flex;
        flex-direction: column;
        gap: 0.1rem;
        padding-left: 0.6rem;
        border-left: 2px solid var(--border);
      }
      .link {
        background: none;
        border: 0;
        padding: 0;
        color: var(--accent-text);
        font: inherit;
        text-align: left;
        cursor: pointer;
      }
      .about {
        cursor: pointer;
        background: none;
      }
      .acts {
        display: flex;
        gap: 0.4rem;
      }
      .move.you {
        color: var(--amber);
      }
    `,
  ],
})
export class TeamApplicationComponent {
  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);

  /** The team that leads it. */
  readonly team = input.required<TeamView>();
  /** The application as it is now (null: it could not be read). */
  readonly loaded = output<TeamApplication | null>();
  /** A part nobody works on yet is to be started. */
  readonly start = output<TeamSlotView>();
  readonly openGoal = output<number>();
  readonly openTask = output<number>();

  protected readonly app = signal<TeamApplication | null>(null);
  protected readonly busy = signal(false);
  protected readonly error = signal('');
  protected readonly pauseAsk = signal<RoleToPause[] | null>(null);
  private readonly id = computed(() => this.team().id);
  /** The teams it is of, by id: another one there is another read. */
  private readonly members = computed(() => (this.team().leads ?? []).map((l) => l.team).join(' '));
  private timer: ReturnType<typeof setTimeout> | undefined;
  private asked = 0;

  protected readonly shared = sharedWords;
  protected readonly given = givenWords;

  constructor() {
    const destroy = inject(DestroyRef);
    effect(() => {
      const [id, members] = [this.id(), this.members()];
      untracked(() => {
        if (this.app()?.lead !== id) this.app.set(null);
        if (members) void this.load();
        else this.keep(null);
      });
    });
    this.realtime.teams$.pipe(takeUntilDestroyed(destroy)).subscribe((f) => {
      const of = f.team?.id ?? f.teamId ?? f.removed;
      if (of && (of === this.id() || this.members().split(' ').includes(of))) this.soon();
    });
    this.realtime.refetch$.pipe(takeUntilDestroyed(destroy)).subscribe(() => this.soon());
    destroy.onDestroy(() => clearTimeout(this.timer));
  }

  /** Read it again shortly: one read for a run of changes. */
  private soon(): void {
    if (this.timer !== undefined || !this.members()) return;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      void this.load();
    }, REFRESH_MS);
  }

  private async load(): Promise<void> {
    const n = ++this.asked;
    try {
      const app = await this.api.teamApplication(this.id());
      if (n !== this.asked) return;
      this.error.set('');
      this.keep(app);
    } catch (e) {
      if (n === this.asked) this.error.set(describeError(e).text);
    }
  }

  private keep(app: TeamApplication | null): void {
    this.app.set(app);
    this.loaded.emit(app);
  }

  /** The leading team, the teams that work for it, then the parts nobody
   * started. */
  protected readonly rows = computed<Row[]>(() => {
    const t = this.team();
    const slots = t.teamSlots ?? [];
    const at = new Map((this.app()?.teams ?? []).map((x) => [x.id, x]));
    const led = (t.leads ?? []).map((l) => {
      const slot = slots.find((s) => s.started?.team === l.team);
      const title = slot?.title ?? tr('Another part');
      const row = { key: l.team, title, here: false, id: l.team, label: l.label };
      return { ...row, slot, at: at.get(l.team) };
    });
    const open = slots.filter((s) => !s.started);
    return [
      { key: t.id, title: t.label, here: true, id: t.id, label: t.label, at: at.get(t.id) },
      ...led,
      ...open.map((s) => ({ key: `slot ${s.id}`, title: s.title, here: false, slot: s })),
    ];
  });

  /** "3 teams, 4 of 9 at work, about $12.40". */
  protected readonly sum = computed(() => {
    const app = this.app();
    if (!app) return '';
    const of = (k: 'roles' | 'running' | 'idle' | 'waiting') =>
      app.teams.reduce((n, t) => n + t.sessions[k], 0);
    const sessions = {
      roles: of('roles'),
      running: of('running'),
      idle: of('idle'),
      waiting: of('waiting'),
    };
    const parts = [tr('{n} teams', { n: app.teams.length }), sessionsWords(sessions)];
    const cost = costWords(app.total);
    return (cost ? [...parts, cost] : parts).join(' · ');
  });

  protected readonly heldTogether = computed(
    () => !!this.app()?.teams.some((t) => t.paused?.whole),
  );
  protected readonly runs = computed(() => !!this.app()?.teams.some((t) => !t.stopped));
  protected readonly mayPause = computed(
    () => !!this.app()?.teams.some((t) => !t.stopped && !t.paused),
  );

  protected facts(t: AppTeam): string {
    const cost = costWords(t.cost);
    return cost ? `${sessionsWords(t.sessions)} · ${cost}` : sessionsWords(t.sessions);
  }

  /** What it owns, or where its repository belongs in the whole. */
  protected place(r: Row): string {
    if (r.here) return '';
    const mount = r.at?.ledBy?.mount ?? (r.id ? undefined : r.slot?.mount);
    if (mount) return tr('{folder}, a repository of its own', { folder: mount });
    return (r.at?.ledBy?.owns ?? r.slot?.owns ?? []).join(', ');
  }

  protected move(g: AppGoal): string {
    const app = this.app();
    return app && g.next ? moveWords(g.next, app) : '';
  }

  /** What the leading team has for it that it does not work on yet. */
  protected upcoming(t: AppTeam): AppTask[] {
    return t.tasks.filter((x) => !!givenWords(x));
  }

  private async act(fn: () => Promise<TeamApplication | void>): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      const app = await fn();
      if (app) this.keep(app);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  protected pause(): void {
    void this.act(async () => {
      try {
        return await this.api.pauseApplication(this.id(), {});
      } catch (e) {
        const ask = rolesToPause(e);
        if (!ask) throw e;
        this.pauseAsk.set(ask);
        return undefined;
      }
    });
  }

  protected confirmPause(now: boolean): void {
    void this.act(async () => {
      const app = await this.api.pauseApplication(this.id(), { now, confirmed: true });
      this.pauseAsk.set(null);
      return app;
    });
  }

  protected goOn(): void {
    void this.act(() => this.api.unpauseApplication(this.id()));
  }

  protected stop(): void {
    const sure = tr(
      'Stop every team of this application? Their conversations are kept, and you resume each team by itself.',
    );
    if (confirm(sure)) void this.act(() => this.api.stopApplication(this.id()));
  }
}
