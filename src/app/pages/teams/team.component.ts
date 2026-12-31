import {
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ActivatedRoute, ParamMap, Router, RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { RealtimeService } from '../../core/realtime.service';
import {
  CheckPlace,
  RoleView,
  TeamGoal,
  TeamMessage,
  TeamNeedOf,
  TeamTask,
  TeamView,
  TemplateEntry,
  checkName,
  goalsInOrder,
  needsOfTeam,
  withTeamNeeds,
  upsertGoal,
  upsertMessage,
  upsertTask,
} from '../../core/teams';
import { TeamApplication } from '../../core/application';
import { ChecksAsk } from '../../core/team-checks';
import { LinksAsk, TeamRequest, TeamSlotView } from '../../core/team-links';
import { IconComponent } from '../../shared/icon.component';
import { PageHeadComponent, PageState } from '../../shared/page-head.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { ChecksAskComponent } from './checks-ask.component';
import { LinksAskComponent } from './links-ask.component';
import { RoleRequestSheetComponent } from './role-request-sheet.component';
import { StartPreset, StartTeamSheetComponent } from './start-team-sheet.component';
import { TeamActivityComponent } from './team-activity.component';
import { TeamApplicationComponent } from './team-application.component';
import { TeamBoardComponent } from './team-board.component';
import { TeamLinksComponent } from './team-links.component';
import { TeamNeedsComponent } from './team-needs.component';
import { RoleToPause, TeamPauseSheetComponent, rolesToPause } from './team-pause-sheet.component';
import { RoleTaken, TeamRosterComponent } from './team-roster.component';
import { TeamSourcesComponent } from './team-sources.component';
import { TeamToolsComponent } from './team-tools.component';
import { TeamQuickComponent } from './team-quick.component';
import { TeamUnaskedComponent } from './team-unasked.component';
import { TeamSpreadComponent } from './team-spread.component';
import { TeamRequestSheetComponent } from './team-request-sheet.component';
import { TeamRoutinesComponent } from './team-routines.component';
import { TeamThreadComponent } from './team-thread.component';
import { TemplateSheetComponent } from './template-sheet.component';

/** What the address asks the page to open once the team is shown (a link
 * from *Needs you*): a goal's sheet, a task's, a role request's, or a
 * role's card. */
interface Wanted {
  goal?: number;
  task?: number;
  request?: number;
  teamRequest?: number;
  role?: string;
}

function wantedOf(q: ParamMap): Wanted | null {
  const n = (k: string) => {
    const v = Number(q.get(k));
    return Number.isInteger(v) && v > 0 ? v : undefined;
  };
  const w: Wanted = {
    goal: n('goal'),
    task: n('task'),
    request: n('request'),
    teamRequest: n('teamRequest'),
    role: q.get('role') || undefined,
  };
  return (w.goal ?? w.task ?? w.request ?? w.teamRequest ?? w.role) ? w : null;
}

/** One team: its head (pause, continue, stop, resume, remove), its brief,
 * what it needs from you (`TeamNeedsComponent`, first), its roster
 * (`TeamRosterComponent`), its thread (`TeamThreadComponent`), its board
 * (`TeamBoardComponent`), its routines (`TeamRoutinesComponent`) and its
 * activity and cost (`TeamActivityComponent`). It loads the team, its
 * tasks, its goals and its thread, keeps them current from the live
 * frames, and does what the roster and the needs ask. A phone follows it, pauses it, writes to the
 * roles, adds goals and tasks, approves a plan, answers a question or a
 * role request, reprioritises and cancels. */
@Component({
  selector: 'mc-team',
  imports: [
    RouterLink,
    ChecksAskComponent,
    IconComponent,
    PageHeadComponent,
    RoleRequestSheetComponent,
    LinksAskComponent,
    StartTeamSheetComponent,
    TeamLinksComponent,
    TeamRequestSheetComponent,
    TPipe,
    TeamActivityComponent,
    TeamApplicationComponent,
    TeamNeedsComponent,
    TeamRosterComponent,
    TeamSourcesComponent,
    TeamToolsComponent,
    TeamQuickComponent,
    TeamUnaskedComponent,
    TeamSpreadComponent,
    TeamThreadComponent,
    TeamBoardComponent,
    TeamPauseSheetComponent,
    TeamRoutinesComponent,
    TemplateSheetComponent,
    TimeAgoComponent,
  ],
  template: `
    <div class="page">
      <a class="back muted small" routerLink="/teams"
        ><mc-icon name="back" [size]="14" /> {{ 'Teams' | t }}</a
      >
      @if (team(); as t) {
        <mc-page-head
          [heading]="t.label"
          [named]="true"
          [state]="stoppedState()"
          [lede]="
            (t.copyOf ? '{template}, in {project}, a copy of {of}' : '{template}, in {project}')
              | t: { template: t.templateName, project: t.project, of: t.copyOf ?? '' }
          "
          help="teams"
        >
          @if (t.stopped) {
            <button class="btn" type="button" [disabled]="busy()" (click)="resume()">
              <mc-icon name="play" [size]="14" /> {{ 'Resume' | t }}
            </button>
            <button class="btn ghost" type="button" [disabled]="busy()" (click)="remove()">
              {{ 'Remove' | t }}
            </button>
          } @else {
            @if (t.paused) {
              <button
                class="btn primary"
                type="button"
                name="go-on"
                [disabled]="busy()"
                [title]="'Its sessions go on, told what stopped, and what waited reaches them' | t"
                (click)="goOn()"
              >
                <mc-icon name="play" [size]="14" /> {{ 'Continue' | t }}
              </button>
            } @else {
              <button
                class="btn"
                type="button"
                name="pause"
                [disabled]="busy()"
                [title]="
                  'Each session pauses at a safe moment; nothing new starts until it goes on' | t
                "
                (click)="pause()"
              >
                <mc-icon name="pause" [size]="14" /> {{ 'Pause the team' | t }}
              </button>
            }
            <button class="btn" type="button" [disabled]="busy()" (click)="stop()">
              <mc-icon name="stop" [size]="14" /> {{ 'Stop the team' | t }}
            </button>
          }
          <button
            class="btn ghost"
            type="button"
            name="change-team"
            [disabled]="busy()"
            (click)="change()"
          >
            <mc-icon name="edit" [size]="14" /> {{ 'Change the team' | t }}
          </button>
        </mc-page-head>
        @if (t.paused && !t.stopped) {
          <div class="notice warn paused" role="status">
            <div class="pl">
              <span
                >{{ 'Paused by {by}' | t: { by: t.paused.by } }} · <mc-time [ms]="t.paused.since"
              /></span>
              <span class="small">{{
                'Nothing of it starts or is handed out, and what is written to its roles waits until it goes on.'
                  | t
              }}</span>
              @if (pausing(); as names) {
                <span class="small">{{
                  'Still finishing their step: {roles}.' | t: { roles: names }
                }}</span>
              }
            </div>
            @if (pausing()) {
              <button
                class="btn small"
                type="button"
                name="pause-now"
                [disabled]="busy()"
                [title]="'Stop their steps now: Claude is told to check whether they finished' | t"
                (click)="pauseNow()"
              >
                {{ 'Pause them now' | t }}
              </button>
            }
          </div>
        }
        <mc-links-ask class="confirm" [ask]="ending" [busy]="busy()" />
        @if (t.brief) {
          <details class="brief">
            <summary class="muted small">{{ "The lead's brief" | t }}</summary>
            <p class="small">{{ t.brief }}</p>
          </details>
        }
        <mc-team-sources [team]="t" (changed)="team.set($event)" />
        <mc-team-tools [team]="t" (changed)="team.set($event)" />
        @if (!t.stopped) {
          <mc-team-quick [team]="t" (changed)="team.set($event)" />
          <mc-team-spread [team]="t" (changed)="team.set($event)" />
          <mc-team-unasked [team]="t" (changed)="team.set($event)" />
        }
        @if (t.checkMachines?.length && !t.stopped) {
          <details class="brief places" [open]="placesOff()">
            <summary class="muted small">{{ 'Where its checks run' | t }}</summary>
            <ul class="small">
              @for (c of t.checkMachines; track c.check) {
                <li [attr.data-check]="c.check">
                  <strong>{{ checkTitle(c.check) }}</strong> ·
                  <span>{{ placeName(c) }}</span>
                  @if (c.whyNot) {
                    <span class="why">{{ c.whyNot }}</span>
                  }
                </li>
              }
            </ul>
          </details>
        }
        <mc-checks-ask
          class="confirm"
          [ask]="resuming"
          [label]="'Run it and resume the team' | t"
          [busy]="busy()"
          (answered)="resume($event)"
        />
        <mc-checks-ask
          class="confirm"
          [ask]="confirming"
          [label]="'Confirm the command' | t"
          [busy]="busy()"
          (answered)="confirmGate($event)"
        />
        @if (error()) {
          <p class="notice error" role="alert">{{ error() }}</p>
        }

        <mc-team-needs
          [needs]="needs()"
          [here]="t.id"
          [busy]="busy()"
          (act)="answer($event)"
          (gateToLead)="gateToLead()"
        />
        <mc-team-links [team]="t" (changedTeam)="team.set($event)" />
        @if (!t.ledBy) {
          <mc-team-application
            [team]="t"
            (loaded)="application.set($event)"
            (start)="startLinked({ slot: $event })"
            (openGoal)="board.showGoal($event)"
            (openTask)="board.open($event)"
          />
        }
        <mc-team-roster
          [team]="t"
          [tasks]="tasks()"
          [busy]="busy()"
          (startRole)="startRole($event)"
          (stopRole)="stopRole($event)"
          (keepClaude)="keepClaude($event)"
          (release)="release($event)"
          (take)="take($event)"
          (changeRole)="change($event)"
        />
        <mc-team-thread
          [team]="t"
          [messages]="messages()"
          [loadError]="threadError()"
          [tasks]="tasks()"
          (sent)="messageIn($event)"
          (openTask)="board.open($event)"
          (openGoal)="board.showGoal($event)"
        />
        <mc-team-board
          #board
          [team]="t"
          [tasks]="tasks()"
          [goals]="goals()"
          [messages]="messages()"
          (changed)="changed($event)"
          (goalChanged)="goalChanged($event)"
        />
        <mc-team-routines class="routines" [team]="t" (openTask)="board.open($event)" />
        <mc-team-activity
          class="activity"
          [team]="t"
          [tasks]="tasks()"
          [goals]="goals()"
          [messages]="messages()"
          (openTask)="board.open($event)"
          (openGoal)="board.showGoal($event)"
        />
        <mc-template-sheet
          mode="team"
          [team]="t"
          [role]="changing()?.role ?? null"
          [open]="!!changing()"
          (teamChanged)="team.set($event)"
          (closed)="changing.set(null)"
        />
        <mc-role-request-sheet
          [team]="t"
          [request]="request()"
          [open]="requestId() !== null"
          (answered)="requestAnswered($event)"
          (closed)="requestId.set(null)"
        />
        <mc-team-request-sheet
          [team]="t"
          [request]="teamRequest()"
          [open]="teamRequestId() !== null"
          (answered)="teamRequestAnswered($event)"
          (start)="startLinked({ request: $event })"
          (closed)="teamRequestId.set(null)"
        />
        @if (starting(); as s) {
          <mc-start-team-sheet
            [open]="true"
            [templates]="templates()"
            [preset]="s"
            (closed)="starting.set(null)"
            (started)="linkedStarted($event)"
          />
        }
        <mc-team-pause-sheet
          [roles]="pauseAsk()"
          [busy]="busy()"
          (confirmed)="confirmPause($event)"
          (closed)="pauseAsk.set(null)"
        />
      } @else if (loading()) {
        <p class="muted">{{ 'Loading…' | t }}</p>
      } @else {
        <p class="notice error">{{ error() || ('No such team.' | t) }}</p>
      }
    </div>
  `,
  styles: [
    `
      .back {
        display: inline-flex;
        align-items: center;
        gap: 0.25rem;
        margin-bottom: 0.4rem;
        text-decoration: none;
      }
      .brief p {
        white-space: pre-wrap;
      }
      .places ul {
        list-style: none;
        margin: 0.35rem 0 0;
        padding: 0;
        display: flex;
        flex-direction: column;
        gap: 0.25rem;
      }
      .places li {
        overflow-wrap: anywhere;
      }
      .places .why {
        display: block;
        color: var(--amber);
      }
      .confirm:not(:empty) {
        margin-bottom: 0.75rem;
      }
      .routines,
      .activity {
        margin-top: 1.25rem;
      }
      .paused {
        display: flex;
        align-items: flex-start;
        gap: 0.55rem;
        margin-bottom: 0.75rem;
      }
      .pl {
        flex: 1 1 auto;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 0.15rem;
      }
    `,
  ],
})
export class TeamComponent {
  private api = inject(ApiService);
  private realtime = inject(RealtimeService);
  private router = inject(Router);
  private injector = inject(Injector);
  private host = inject(ElementRef);
  private readonly route = inject(ActivatedRoute);
  private readonly board = viewChild(TeamBoardComponent);

  /** The team shown: the page goes on to another one it links to. */
  private readonly id = signal(this.route.snapshot.paramMap.get('id') ?? '');
  protected readonly team = signal<TeamView | null>(null);
  protected readonly tasks = signal<TeamTask[]>([]);
  /** The board's goals, in its order. */
  protected readonly goals = signal<TeamGoal[]>([]);
  /** The team's thread, oldest first. */
  protected readonly messages = signal<TeamMessage[]>([]);
  /** Why the thread could not be read. */
  protected readonly threadError = signal('');
  protected readonly loading = signal(true);
  protected readonly busy = signal(false);
  /** A stopped or paused team says so beside its name. */
  protected readonly stoppedState = computed<PageState | null>(() => {
    const t = this.team();
    if (t?.stopped) return { tone: 'warn', text: tr('stopped') };
    return t?.paused ? { tone: 'warn', text: tr('paused') } : null;
  });
  /** What works in its sessions, asked about before it pauses (`409
   * confirm_pause`); null: nothing to confirm. */
  protected readonly pauseAsk = signal<RoleToPause[] | null>(null);
  /** The roles of a paused team still finishing their step, by title. */
  protected readonly pausing = computed(() => {
    const t = this.team();
    const ids = t?.paused?.pausing ?? [];
    return ids.map((id) => t?.roles.find((r) => r.id === id)?.title ?? id).join(', ');
  });
  protected readonly error = signal('');
  /** A computer some of its checks run on cannot run them now. */
  protected readonly placesOff = computed(
    () => !!this.team()?.checkMachines?.some((c) => !!c.whyNot),
  );
  /** What a resume asks first about the checks Mother Claude runs. */
  protected readonly resuming = new ChecksAsk();
  /** The team's roles and settings are being changed, a role shown first
   * (docs/TEAMS.md "Changing a running team"). */
  protected readonly changing = signal<{ role: string | null } | null>(null);
  /** The application it leads, when other teams work for it. */
  protected readonly application = signal<TeamApplication | null>(null);
  /** What it waits for from you (docs/TEAMS.md "What needs you") — and, of
   * an application it leads, what any of its teams does. */
  protected readonly needs = computed(() => {
    const t = this.team();
    if (!t) return [];
    const app = this.application();
    return app?.lead === t.id ? withTeamNeeds(app.needs, t) : needsOfTeam(t);
  });
  /** The role request whose sheet is open (null: none). */
  protected readonly requestId = signal<number | null>(null);
  /** That request while it is open: null once answered, here or elsewhere. */
  protected readonly request = computed(
    () => this.team()?.roleRequests?.find((r) => r.id === this.requestId()) ?? null,
  );
  /** The team request whose sheet is open (null: none), and that request
   * while it is open. */
  protected readonly teamRequestId = signal<number | null>(null);
  protected readonly teamRequest = computed(
    () => this.team()?.teamRequests?.find((r) => r.id === this.teamRequestId()) ?? null,
  );
  /** What a stop or a removal asks first when another team is linked to
   * this one. */
  protected readonly ending = new LinksAsk();
  /** *Start a team* for one that works for this one; null: closed. */
  protected readonly starting = signal<StartPreset | null>(null);
  protected readonly templates = signal<TemplateEntry[]>([]);
  /** What confirming the checks as they are asks first (settings that
   * change nothing else). */
  protected readonly confirming = new ChecksAsk();
  /** What the address asked to open, until the team is shown. */
  private wanted: Wanted | null = null;

  constructor() {
    void this.load();
    const destroy = inject(DestroyRef);
    this.route.paramMap.pipe(takeUntilDestroyed(destroy)).subscribe((p) => {
      const id = p.get('id') ?? '';
      if (id !== this.id()) this.show(id);
    });
    this.realtime.teams$.pipe(takeUntilDestroyed(destroy)).subscribe((f) => {
      if (f.team?.id === this.id()) this.team.set(f.team);
      if (f.task && f.teamId === this.id()) {
        const task = f.task;
        this.tasks.update((list) => upsertTask(list, task));
      }
      if (f.goal && f.teamId === this.id()) this.goalChanged(f.goal);
      if (f.message && f.teamId === this.id()) this.messageIn(f.message);
      if (f.removed === this.id()) void this.router.navigate(['/teams']);
    });
    this.realtime.refetch$.pipe(takeUntilDestroyed(destroy)).subscribe(() => void this.load());
    this.route.queryParamMap.pipe(takeUntilDestroyed(destroy)).subscribe((q) => {
      this.wanted = wantedOf(q);
      this.openWanted();
    });
  }

  /** Another team's page: nothing of the one before stays. */
  private show(id: string): void {
    this.id.set(id);
    this.team.set(null);
    this.tasks.set([]);
    this.goals.set([]);
    this.messages.set([]);
    this.requestId.set(null);
    this.teamRequestId.set(null);
    this.changing.set(null);
    this.pauseAsk.set(null);
    this.starting.set(null);
    this.application.set(null);
    for (const ask of [this.resuming, this.confirming, this.ending]) ask.clear();
    void this.load();
  }

  /** Open what the address asked for, once the team (and its board) shows. */
  private openWanted(): void {
    if (!this.wanted || !this.team()) return;
    afterNextRender(
      () => {
        const w = this.wanted;
        const board = this.board();
        if (!w || !board) return;
        this.wanted = null;
        if (w.request !== undefined) this.requestId.set(w.request);
        else if (w.teamRequest !== undefined) this.teamRequestId.set(w.teamRequest);
        else if (w.goal !== undefined) board.showGoal(w.goal);
        else if (w.task !== undefined) board.open(w.task);
        else if (w.role !== undefined) this.showRole(w.role);
      },
      { injector: this.injector },
    );
  }

  /** A role's card in the roster, scrolled to and focused: what a stalled
   * need is about (its session, its state, Stop). The roster shows with the
   * team, so its card is there. */
  private showRole(id: string): void {
    const card = [
      ...(this.host.nativeElement as HTMLElement).querySelectorAll<HTMLElement>(
        'mc-team-roster [data-role]',
      ),
    ].find((c) => c.dataset['role'] === id);
    if (!card) return;
    card.scrollIntoView({ block: 'center', behavior: 'smooth' });
    card.focus({ preventScroll: true });
  }

  protected async load(): Promise<void> {
    this.loading.set(true);
    const id = this.id();
    try {
      const [team, tasks, goals, thread] = await Promise.all([
        this.api.getTeam(this.id()),
        this.api.getTeamTasks(this.id()),
        this.api.getTeamGoals(this.id()),
        // A thread that cannot be read says so in its place, and leaves the
        // team and its board.
        this.api.getTeamMessages(this.id()).then(
          (r) => ({ messages: r.messages, error: '' }),
          (e: unknown) => ({ messages: [] as TeamMessage[], error: describeError(e).text }),
        ),
      ]);
      if (id !== this.id()) return;
      this.team.set(team);
      this.tasks.set(tasks.tasks);
      this.goals.set(goalsInOrder(goals.goals));
      this.messages.set(thread.messages);
      this.threadError.set(thread.error);
      this.error.set('');
      this.openWanted();
    } catch (e) {
      if (id === this.id()) this.error.set(describeError(e).text);
    } finally {
      if (id === this.id()) this.loading.set(false);
    }
  }

  private async act(fn: () => Promise<TeamView | void>): Promise<void> {
    this.busy.set(true);
    this.error.set('');
    try {
      const view = await fn();
      if (view) this.team.set(view);
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.busy.set(false);
    }
  }

  protected checkTitle(id: string): string {
    return checkName(this.team()?.integration, id);
  }

  /** "DESKTOP-PC", "This Mac". */
  protected placeName(c: CheckPlace): string {
    return c.machine ? c.name : tr('This {computer}', { computer: computerNoun() });
  }

  protected stop(): void {
    if (!confirm(tr('Stop every role session of this team? Their conversations are kept.'))) {
      return;
    }
    this.stopIt(false);
  }

  /** Stop it; `links`: you saw which other team that touches. */
  private stopIt(links: boolean): void {
    void this.act(async () => {
      try {
        return await this.api.stopTeam(this.id(), links);
      } catch (e) {
        if (!this.ending.asked(e, 'stop', () => this.stopIt(true))) throw e;
        return undefined;
      }
    });
  }

  /** Resume the team; `accept`: the SHA-256 of the commands the person
   * confirmed, for a team whose gate and checks Mother Claude runs. */
  protected resume(accept?: string): void {
    void this.act(async () => {
      try {
        const view = await this.api.resumeTeam(this.id(), this.resuming.answer(accept));
        this.resuming.clear();
        return view;
      } catch (e) {
        if (!this.resuming.asked(e, accept)) throw e;
        return undefined;
      }
    });
  }

  /** Pause the team; what works in its sessions is shown first. */
  protected pause(): void {
    void this.act(async () => {
      try {
        return await this.api.pauseTeam(this.id(), {});
      } catch (e) {
        const ask = rolesToPause(e);
        if (!ask) throw e;
        this.pauseAsk.set(ask);
        return undefined;
      }
    });
  }

  /** The person saw what works: pause once each step is done, or `now`. */
  protected confirmPause(now: boolean): void {
    void this.act(async () => {
      const view = await this.api.pauseTeam(this.id(), { now, confirmed: true });
      this.pauseAsk.set(null);
      return view;
    });
  }

  /** Paused, still finishing steps: stop them now. */
  protected pauseNow(): void {
    void this.act(() => this.api.pauseTeam(this.id(), { now: true, confirmed: true }));
  }

  /** The paused team goes on. */
  protected goOn(): void {
    void this.act(() => this.api.unpauseTeam(this.id()));
  }

  protected remove(): void {
    if (!confirm(tr('Remove this team? Its board stays with the project.'))) return;
    this.removeIt(false);
  }

  private removeIt(links: boolean): void {
    void this.act(async () => {
      try {
        await this.api.removeTeam(this.id(), links);
        await this.router.navigate(['/teams']);
      } catch (e) {
        if (!this.ending.asked(e, 'remove', () => this.removeIt(true))) throw e;
      }
    });
  }

  /** Start a team that works for this one: a part its template names, or
   * the one its lead asked for. */
  protected startLinked(part: { slot?: TeamSlotView; request?: TeamRequest }): void {
    const slot = part.request?.slot ?? part.slot;
    this.teamRequestId.set(null);
    this.starting.set({
      template: slot?.template ?? '',
      link: { team: this.id(), ...part },
    });
    if (!this.templates().length) void this.loadTemplates();
  }

  private async loadTemplates(): Promise<void> {
    try {
      this.templates.set((await this.api.getTeamTemplates()).templates);
    } catch (e) {
      this.error.set(tr('Could not load the templates: {error}', { error: describeError(e).text }));
    }
  }

  /** It runs: its page opens. */
  protected linkedStarted(team: TeamView): void {
    this.starting.set(null);
    void this.router.navigate(['/teams', team.id]);
  }

  protected startRole(r: RoleView): void {
    void this.act(async () => {
      const out = await this.api.startTeamRole(this.id(), r.id);
      if (out.state === 'waiting') {
        this.error.set(
          tr('The {role} role waits: {reasons}', {
            role: r.title,
            reasons: (out.reasons ?? []).join('; '),
          }),
        );
      }
      return this.api.getTeam(this.id());
    });
  }

  protected stopRole(r: RoleView): void {
    void this.act(() => this.api.stopTeamRole(this.id(), r.id));
  }

  protected keepClaude(r: RoleView): void {
    void this.act(() => this.api.keepClaudeInRole(this.id(), r.id));
  }

  protected release(r: RoleView): void {
    void this.act(() => this.api.releaseTeamRole(this.id(), r.id));
  }

  /** Change the team: its roles and settings, `role` shown first. */
  protected change(role?: RoleView): void {
    this.changing.set({ role: role?.id ?? null });
  }

  /** Give a role to a running session (the roster asked the person). */
  protected take({ role, sessionId }: RoleTaken): void {
    void this.act(() => this.api.takeTeamRole(this.id(), role.id, sessionId));
  }

  /** A message of the thread: written here, new, or it reached a role. */
  protected messageIn(message: TeamMessage): void {
    this.messages.update((list) => upsertMessage(list, message));
  }

  /** A task a sheet created or changed. */
  protected changed(task: TeamTask): void {
    this.tasks.update((list) => upsertTask(list, task));
  }

  /** A goal a sheet created or changed, or a frame brought. */
  protected goalChanged(goal: TeamGoal): void {
    this.goals.update((list) => upsertGoal(list, goal));
  }

  /** Answer what needs you: its sheet, or what answers it here. */
  protected answer(n: TeamNeedOf): void {
    const board = this.board();
    switch (n.kind) {
      case 'plan':
      case 'finalReview':
        if (n.goal !== undefined) board?.showGoal(n.goal);
        return;
      case 'roleRequest':
        if (n.request !== undefined) this.requestId.set(n.request);
        return;
      case 'teamRequest':
        if (n.request !== undefined) this.teamRequestId.set(n.request);
        return;
      case 'roleFailed': {
        const role = this.team()?.roles.find((r) => r.id === n.role);
        if (role) this.startRole(role);
        return;
      }
      case 'gate':
        if (n.task !== undefined) board?.open(n.task);
        else this.confirmGate();
        return;
      case 'stalled':
        if (n.role !== undefined) this.showRole(n.role);
        return;
      case 'question':
      case 'checkWaits':
        // A task's holder asks on its task, the lead on a goal; checks run
        // on either.
        if (n.task !== undefined) board?.open(n.task);
        else if (n.goal !== undefined) board?.showGoal(n.goal);
        return;
      default:
        if (n.task !== undefined) board?.open(n.task);
    }
  }

  /** Settings that change nothing else confirm the commands as they are:
   * the server asks for them first (`409 confirm_command`); `accept`: their
   * SHA-256, once the person did. */
  protected confirmGate(accept?: string): void {
    void this.act(async () => {
      try {
        const view = await this.api.changeTeamSettings(
          this.id(),
          {},
          this.confirming.answer(accept),
        );
        this.confirming.clear();
        return view;
      } catch (e) {
        if (!this.confirming.asked(e, accept)) throw e;
        return undefined;
      }
    });
  }

  /** The lead runs the gate again, as before Mother Claude did. */
  protected gateToLead(): void {
    void this.act(async () => {
      const view = await this.api.changeTeamSettings(this.id(), {
        integration: { gateRunner: null, gateMinutes: null },
      });
      this.confirming.clear();
      return view;
    });
  }

  /** A team request declined: the team as it is now. */
  protected teamRequestAnswered(view: TeamView): void {
    this.team.set(view);
    this.teamRequestId.set(null);
  }

  /** A role request answered: the team as it is now. */
  protected requestAnswered(view: TeamView): void {
    this.team.set(view);
    this.requestId.set(null);
  }
}
