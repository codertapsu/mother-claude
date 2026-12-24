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

import {
  ACTIVITY_PAGE,
  ACTIVITY_PAGE_MAX,
  ActivityEvent,
  ActivityKind,
  GoalCost,
  TeamCosts,
  activityDetail,
  activityIcon,
  activityText,
} from '../../core/activity';
import { ApiService, describeError } from '../../core/api.service';
import { estimateNoteText, onChatGpt } from '../../core/capacity';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { storageGet, storageSet } from '../../core/platform';
import { TeamGoal, TeamMessage, TeamTask, TeamView } from '../../core/teams';
import { IconComponent, IconName } from '../../shared/icon.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { formatTokens, formatUsd } from '../../shared/util';

/** Whether the section is open, kept per device. */
const OPEN_KEY = 'mc_team_activity';
/** A burst of changes is read once, this long after the last. */
const SETTLE_MS = 800;

type Filter = 'all' | ActivityKind;

/**
 * The team page's activity and cost (docs/TEAMS.md "Activity and cost"):
 * what the work of each goal on its board cost (estimates, every model
 * together; a goal a tap away), and what happened — on the board, in the
 * thread, to the team itself — newest first, by kind, *Show earlier* for
 * more. Closed, it reads nothing; open, it reads again a moment after the
 * team, its board or its thread changed.
 */
@Component({
  selector: 'mc-team-activity',
  imports: [IconComponent, TimeAgoComponent, TPipe],
  template: `
    <div class="head">
      <h2>{{ 'Activity and cost' | t }}</h2>
      <span class="spacer"></span>
      <button
        class="btn small ghost"
        type="button"
        name="toggle-activity"
        [attr.aria-expanded]="open()"
        (click)="toggle()"
      >
        {{ open() ? ('Hide' | t) : ('Show' | t) }}
      </button>
    </div>
    @if (!open()) {
      <p class="muted small lede">
        {{
          'What happened on the board, in the thread and to the team, and what the work of each goal cost.'
            | t
        }}
      </p>
    } @else {
      @if (error()) {
        <p class="notice error" role="alert">{{ error() }}</p>
      }
      @if (costs(); as c) {
        <h3>{{ 'Cost by goal' | t }}</h3>
        @if (!c.goals.length) {
          <p class="muted small">
            {{ 'No task of this board has ended yet: its cost shows once one does.' | t }}
          </p>
        } @else {
          <div class="table-wrap">
            <table class="costs">
              <thead>
                <tr>
                  <th scope="col">{{ 'Goal' | t }}</th>
                  <th scope="col" class="n">{{ 'Completed' | t }}</th>
                  <th
                    scope="col"
                    class="n"
                    [attr.title]="
                      'Plan approvals, questions, verdicts and rulings it asked of you' | t
                    "
                  >
                    {{ 'Needed you' | t }}
                  </th>
                  <th scope="col" class="n">{{ 'Est. cost' | t }}</th>
                  <th scope="col" class="n wide">{{ 'Tokens' | t }}</th>
                  <th scope="col" class="n wide">{{ 'Per completed' | t }}</th>
                </tr>
              </thead>
              <tbody>
                @for (g of c.goals; track g.goal ?? 0) {
                  <tr [attr.data-goal]="g.goal ?? 'none'">
                    <th scope="row" class="name">
                      @if (g.goal !== undefined) {
                        <button class="link" type="button" (click)="openGoal.emit(g.goal)">
                          {{ goalName(g) }}
                        </button>
                      } @else {
                        <span class="muted">{{ 'No goal' | t }}</span>
                      }
                    </th>
                    <td class="n">{{ g.completed }} / {{ g.tasks }}</td>
                    <td class="n">{{ g.neededYou ?? '' }}</td>
                    <td class="n">{{ usd(g.costUsd) }}</td>
                    <td class="n wide">{{ tokens(g.tokens) }}</td>
                    <td class="n wide">{{ usd(g.costPerCompletedUsd) }}</td>
                  </tr>
                }
              </tbody>
              @if (c.total && c.goals.length > 1) {
                <tfoot>
                  <tr>
                    <th scope="row">{{ 'All' | t }}</th>
                    <td class="n">{{ c.total.completed }} / {{ c.total.tasks }}</td>
                    <td class="n">{{ askedOf(c) }}</td>
                    <td class="n">{{ usd(c.total.costUsd) }}</td>
                    <td class="n wide">{{ tokens(c.total.tokens) }}</td>
                    <td class="n wide">{{ usd(c.total.costPerCompletedUsd) }}</td>
                  </tr>
                </tfoot>
              }
            </table>
          </div>
          <p class="muted small note">{{ note(c) }}</p>
        }
      }

      <h3>{{ 'What happened' | t }}</h3>
      <div class="segmented" role="group" [attr.aria-label]="'Show' | t">
        @for (f of filters; track f.id) {
          <button
            type="button"
            [attr.data-filter]="f.id"
            [attr.aria-pressed]="filter() === f.id"
            (click)="choose(f.id)"
          >
            {{ f.label() }}
          </button>
        }
      </div>
      @if (events().length) {
        <ol class="events">
          @for (e of events(); track $index) {
            <li class="event" [attr.data-kind]="e.kind" [attr.data-action]="e.action">
              <mc-icon class="ic" [name]="icon(e)" [size]="14" />
              <div class="body">
                <div class="line">
                  <strong class="by">{{ e.by }}</strong>{{ ' ' }}{{ what(e) }}
                  @if (e.kind === 'goal' && e.goal !== undefined) {
                    {{ ' '
                    }}<button class="link" type="button" (click)="openGoal.emit(e.goal)">
                      {{ e.title || ('Goal {n}' | t: { n: e.goal }) }}
                    </button>
                  } @else if (e.task !== undefined) {
                    {{ ' '
                    }}<button class="link" type="button" (click)="openTask.emit(e.task)">
                      #{{ e.task }}{{ e.kind === 'task' && e.title ? ' ' + e.title : '' }}
                    </button>
                    @if (e.kind !== 'task' && e.title) {
                      {{ ' ' }}<span class="title">“{{ e.title }}”</span>
                    }
                  } @else if (e.title) {
                    {{ ' ' }}<span class="title">“{{ e.title }}”</span>
                  }
                </div>
                @if (detail(e); as d) {
                  <div class="detail muted small">{{ d }}</div>
                }
              </div>
              <mc-time class="faint small when" [ms]="e.at" />
            </li>
          }
        </ol>
        @if (more()) {
          <button
            class="btn small ghost earlier"
            type="button"
            name="earlier"
            [disabled]="loading()"
            (click)="earlier()"
          >
            {{ 'Show earlier' | t }}
          </button>
        }
      } @else if (loaded()) {
        <p class="muted small">{{ 'Nothing of this kind happened yet.' | t }}</p>
      } @else {
        <p class="muted small">{{ 'Loading…' | t }}</p>
      }
    }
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
      .lede {
        margin: 0.4rem 0 0;
      }
      h3 {
        margin: 1rem 0 0.5rem;
        font-size: 0.95rem;
      }
      .table-wrap {
        overflow-x: auto;
        border: 1px solid var(--border);
        border-radius: var(--radius);
        background: var(--panel);
      }
      table {
        width: 100%;
        border-collapse: collapse;
        font-size: 0.85rem;
      }
      th,
      td {
        padding: 0.45rem 0.6rem;
        text-align: left;
        border-bottom: 1px solid var(--border);
        white-space: nowrap;
      }
      thead th {
        color: var(--muted);
        font-weight: 600;
        font-size: 0.75rem;
      }
      tbody tr:last-child th,
      tbody tr:last-child td,
      tfoot th,
      tfoot td {
        border-bottom: 0;
      }
      tfoot th,
      tfoot td {
        border-top: 1px solid var(--border);
        font-weight: 600;
      }
      th.name {
        white-space: normal;
        min-width: 8rem;
        font-weight: 500;
      }
      .n {
        text-align: right;
        font-variant-numeric: tabular-nums;
      }
      .note {
        margin: 0.4rem 0 0;
      }
      .link {
        font: inherit;
        background: none;
        border: 0;
        padding: 0;
        color: var(--accent-text);
        cursor: pointer;
        text-decoration: underline;
        text-align: left;
      }
      .events {
        list-style: none;
        margin: 0.6rem 0 0;
        padding: 0;
        display: flex;
        flex-direction: column;
      }
      .event {
        display: flex;
        align-items: flex-start;
        gap: 0.5rem;
        padding: 0.45rem 0;
        border-bottom: 1px solid var(--border);
        min-width: 0;
      }
      .event:last-child {
        border-bottom: 0;
      }
      .ic {
        flex: 0 0 auto;
        margin-top: 0.15rem;
        color: var(--muted);
      }
      .body {
        flex: 1 1 auto;
        min-width: 0;
      }
      .line {
        overflow-wrap: anywhere;
      }
      .detail {
        margin-top: 0.1rem;
        overflow-wrap: anywhere;
      }
      .when {
        flex: 0 0 auto;
        white-space: nowrap;
      }
      .earlier {
        margin-top: 0.5rem;
      }
      @media (max-width: 640px) {
        .wide {
          display: none;
        }
      }
    `,
  ],
})
export class TeamActivityComponent {
  private readonly api = inject(ApiService);

  readonly team = input.required<TeamView>();
  readonly tasks = input<TeamTask[]>([]);
  readonly goals = input<TeamGoal[]>([]);
  readonly messages = input<TeamMessage[]>([]);
  /** Show a task, or a goal. */
  readonly openTask = output<number>();
  readonly openGoal = output<number>();

  protected readonly open = signal(storageGet(OPEN_KEY) === '1');
  protected readonly filter = signal<Filter>('all');
  /** The events read, newest first. */
  protected readonly events = signal<ActivityEvent[]>([]);
  protected readonly more = signal(false);
  protected readonly loaded = signal(false);
  protected readonly loading = signal(false);
  protected readonly costs = signal<TeamCosts | null>(null);
  protected readonly error = signal('');

  protected readonly filters: readonly { id: Filter; label: () => string }[] = [
    { id: 'all', label: () => tr('Everything') },
    { id: 'task', label: () => tr('Tasks') },
    { id: 'goal', label: () => tr('Goals') },
    { id: 'message', label: () => tr('Messages') },
    { id: 'team', label: () => tr('The team') },
  ];

  /** What changes when something may have happened: the team, its board
   * and its thread as the page has them. */
  private readonly pulse = computed(() => {
    const t = this.team();
    const latest = (xs: readonly { updatedAt: number }[]) =>
      xs.reduce((m, x) => Math.max(m, x.updatedAt), 0);
    const roles = t.roles.map((r) => `${r.id}:${r.state}:${r.sessionId ?? ''}`).join(',');
    const routines = (t.routines ?? []).map((r) => `${r.id}:${r.runs}:${r.enabled}`).join(',');
    return [
      t.id,
      t.stopped,
      t.paused?.since ?? 0,
      roles,
      routines,
      this.tasks().length,
      latest(this.tasks()),
      this.goals().length,
      latest(this.goals()),
      this.messages().at(-1)?.id ?? 0,
    ].join('|');
  });
  private settle: ReturnType<typeof setTimeout> | null = null;
  /** The newest read wins: an older answer that comes later is dropped. */
  private reads = 0;

  constructor() {
    effect(() => {
      this.pulse();
      untracked(() => {
        if (!this.open()) return;
        if (this.loaded() || this.loading()) this.later();
        else void this.refresh();
      });
    });
    inject(DestroyRef).onDestroy(() => {
      if (this.settle) clearTimeout(this.settle);
    });
  }

  protected toggle(): void {
    const open = !this.open();
    this.open.set(open);
    storageSet(OPEN_KEY, open ? '1' : '0');
    if (open) void this.refresh();
  }

  protected choose(f: Filter): void {
    if (f === this.filter()) return;
    this.filter.set(f);
    this.events.set([]);
    this.loaded.set(false);
    void this.refresh();
  }

  /** Read again once things settle. */
  private later(): void {
    if (this.settle) clearTimeout(this.settle);
    this.settle = setTimeout(() => {
      this.settle = null;
      if (this.open()) void this.refresh();
    }, SETTLE_MS);
  }

  private kinds(): ActivityKind[] | undefined {
    const f = this.filter();
    return f === 'all' ? undefined : [f];
  }

  /** The newest events — as many as are shown, up to the most a page
   * holds — and the costs. */
  private async refresh(): Promise<void> {
    const read = ++this.reads;
    const id = this.team().id;
    const limit = Math.min(ACTIVITY_PAGE_MAX, Math.max(ACTIVITY_PAGE, this.events().length));
    this.loading.set(true);
    try {
      const [page, costs] = await Promise.all([
        this.api.getTeamActivity(id, { limit, kinds: this.kinds() }),
        this.api.getTeamCosts(id),
      ]);
      if (read !== this.reads) return;
      this.events.set(page.events);
      this.more.set(page.more);
      this.costs.set(costs);
      this.error.set('');
    } catch (e) {
      if (read === this.reads) this.error.set(describeError(e).text);
    } finally {
      if (read === this.reads) {
        this.loading.set(false);
        this.loaded.set(true);
      }
    }
  }

  /** The page before the last event shown. */
  protected async earlier(): Promise<void> {
    const last = this.events().at(-1);
    if (!last) return;
    const read = ++this.reads;
    this.loading.set(true);
    try {
      const page = await this.api.getTeamActivity(this.team().id, {
        before: last.at,
        limit: ACTIVITY_PAGE,
        kinds: this.kinds(),
      });
      if (read !== this.reads) return;
      this.events.update((list) => [...list, ...page.events]);
      this.more.set(page.more);
    } catch (e) {
      if (read === this.reads) this.error.set(describeError(e).text);
    } finally {
      if (read === this.reads) this.loading.set(false);
    }
  }

  private roleTitle = (id: string): string =>
    this.team().roles.find((r) => r.id === id)?.title ?? id;

  protected what(e: ActivityEvent): string {
    return activityText(e, this.roleTitle);
  }

  protected detail(e: ActivityEvent): string {
    return activityDetail(e);
  }

  protected icon(e: ActivityEvent): IconName {
    return activityIcon(e);
  }

  protected goalName(g: GoalCost): string {
    return g.title ? `${g.goal}. ${g.title}` : tr('Goal {n}', { n: g.goal ?? 0 });
  }

  protected note(c: TeamCosts): string {
    const theirs = onChatGpt(c.total);
    const without = theirs ? ` ${tr('Without a price: {what}.', { what: theirs })}` : '';
    const note = estimateNoteText(c.estimateNote) + without;
    if (!c.pending) return note;
    const reading =
      c.pending === 1
        ? tr('{n} task end is still being read.', { n: c.pending })
        : tr('{n} task ends are still being read.', { n: c.pending });
    return `${note} ${reading}`;
  }

  protected readonly usd = formatUsd;
  protected readonly tokens = formatTokens;

  /** How often the goals the board still has needed you, in all. */
  protected askedOf(c: TeamCosts): number | string {
    const known = c.goals.filter((g) => g.neededYou !== undefined);
    return known.length ? known.reduce((n, g) => n + (g.neededYou ?? 0), 0) : '';
  }
}
