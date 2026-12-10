import { Component, DestroyRef, computed, inject, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { RealtimeService } from '../../core/realtime.service';
import {
  CommandToConfirm,
  RoleView,
  TeamGoal,
  TeamMessage,
  TeamTask,
  TeamView,
  goalsInOrder,
  upsertGoal,
  upsertMessage,
  upsertTask,
} from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { PageHeadComponent, PageState } from '../../shared/page-head.component';
import { GateConfirmComponent, commandToConfirm } from './gate-confirm.component';
import { TeamBoardComponent } from './team-board.component';
import { RoleTaken, TeamRosterComponent } from './team-roster.component';
import { TeamThreadComponent } from './team-thread.component';
import { TemplateSheetComponent } from './template-sheet.component';

/** One team: its head (stop, resume, remove), its brief, its roster
 * (`TeamRosterComponent`), its thread (`TeamThreadComponent`) and its board
 * (`TeamBoardComponent`). It loads the team, its tasks, its goals and its
 * thread, keeps them current from the live frames, and does what the roster
 * asks. A phone follows it, writes to the roles, adds goals and tasks,
 * approves a plan, answers a question, reprioritises and cancels. */
@Component({
  selector: 'mc-team',
  imports: [
    RouterLink,
    GateConfirmComponent,
    IconComponent,
    PageHeadComponent,
    TPipe,
    TeamRosterComponent,
    TeamThreadComponent,
    TeamBoardComponent,
    TemplateSheetComponent,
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
          [lede]="'{template}, in {project}' | t: { template: t.templateName, project: t.project }"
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
        @if (t.brief) {
          <details class="brief">
            <summary class="muted small">{{ "The lead's brief" | t }}</summary>
            <p class="small">{{ t.brief }}</p>
          </details>
        }
        @if (command(); as c) {
          <mc-gate-confirm
            class="confirm"
            [command]="c"
            [label]="'Run it and resume the team' | t"
            [busy]="busy()"
            (confirmed)="resume($event)"
            (cancelled)="command.set(null)"
          />
        }
        @if (error()) {
          <p class="notice error" role="alert">{{ error() }}</p>
        }

        <mc-team-roster
          [team]="t"
          [busy]="busy()"
          (startRole)="startRole($event)"
          (stopRole)="stopRole($event)"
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
        <mc-template-sheet
          mode="team"
          [team]="t"
          [role]="changing()?.role ?? null"
          [open]="!!changing()"
          (teamChanged)="team.set($event)"
          (closed)="changing.set(null)"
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
      .confirm {
        margin-bottom: 0.75rem;
      }
    `,
  ],
})
export class TeamComponent {
  private api = inject(ApiService);
  private realtime = inject(RealtimeService);
  private router = inject(Router);

  private readonly id = inject(ActivatedRoute).snapshot.paramMap.get('id') ?? '';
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
  /** A stopped team says so beside its name. */
  protected readonly stoppedState = computed<PageState | null>(() =>
    this.team()?.stopped ? { tone: 'warn', text: tr('stopped') } : null,
  );
  protected readonly error = signal('');
  /** The gate command a resume must confirm first (`409 confirm_command`). */
  protected readonly command = signal<CommandToConfirm | null>(null);
  /** The team's roles and settings are being changed, a role shown first
   * (docs/TEAMS.md "Changing a running team"). */
  protected readonly changing = signal<{ role: string | null } | null>(null);

  constructor() {
    void this.load();
    const destroy = inject(DestroyRef);
    this.realtime.teams$.pipe(takeUntilDestroyed(destroy)).subscribe((f) => {
      if (f.team?.id === this.id) this.team.set(f.team);
      if (f.task && f.teamId === this.id) {
        const task = f.task;
        this.tasks.update((list) => upsertTask(list, task));
      }
      if (f.goal && f.teamId === this.id) this.goalChanged(f.goal);
      if (f.message && f.teamId === this.id) this.messageIn(f.message);
      if (f.removed === this.id) void this.router.navigate(['/teams']);
    });
    this.realtime.refetch$.pipe(takeUntilDestroyed(destroy)).subscribe(() => void this.load());
  }

  protected async load(): Promise<void> {
    this.loading.set(true);
    try {
      const [team, tasks, goals, thread] = await Promise.all([
        this.api.getTeam(this.id),
        this.api.getTeamTasks(this.id),
        this.api.getTeamGoals(this.id),
        // A thread that cannot be read says so in its place, and leaves the
        // team and its board.
        this.api.getTeamMessages(this.id).then(
          (r) => ({ messages: r.messages, error: '' }),
          (e: unknown) => ({ messages: [] as TeamMessage[], error: describeError(e).text }),
        ),
      ]);
      this.team.set(team);
      this.tasks.set(tasks.tasks);
      this.goals.set(goalsInOrder(goals.goals));
      this.messages.set(thread.messages);
      this.threadError.set(thread.error);
      this.error.set('');
    } catch (e) {
      this.error.set(describeError(e).text);
    } finally {
      this.loading.set(false);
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

  protected stop(): void {
    if (!confirm(tr('Stop every role session of this team? Their conversations are kept.'))) {
      return;
    }
    void this.act(() => this.api.stopTeam(this.id));
  }

  /** Resume the team; `acceptCommand`: the SHA-256 of the gate command the
   * person confirmed, for a team whose gate Mother Claude runs. */
  protected resume(acceptCommand?: string): void {
    void this.act(async () => {
      try {
        const view = await this.api.resumeTeam(this.id, acceptCommand);
        this.command.set(null);
        return view;
      } catch (e) {
        const ask = acceptCommand ? null : commandToConfirm(e);
        if (!ask) throw e;
        this.command.set(ask);
        return undefined;
      }
    });
  }

  protected remove(): void {
    if (!confirm(tr('Remove this team? Its board stays with the project.'))) return;
    void this.act(async () => {
      await this.api.removeTeam(this.id);
      await this.router.navigate(['/teams']);
    });
  }

  protected startRole(r: RoleView): void {
    void this.act(async () => {
      const out = await this.api.startTeamRole(this.id, r.id);
      if (out.state === 'waiting') {
        this.error.set(
          tr('The {role} role waits: {reasons}', {
            role: r.title,
            reasons: (out.reasons ?? []).join('; '),
          }),
        );
      }
      return this.api.getTeam(this.id);
    });
  }

  protected stopRole(r: RoleView): void {
    void this.act(() => this.api.stopTeamRole(this.id, r.id));
  }

  protected release(r: RoleView): void {
    void this.act(() => this.api.releaseTeamRole(this.id, r.id));
  }

  /** Change the team: its roles and settings, `role` shown first. */
  protected change(role?: RoleView): void {
    this.changing.set({ role: role?.id ?? null });
  }

  /** Give a role to a running session (the roster asked the person). */
  protected take({ role, sessionId }: RoleTaken): void {
    void this.act(() => this.api.takeTeamRole(this.id, role.id, sessionId));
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
}
