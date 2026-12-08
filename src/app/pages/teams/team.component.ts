import { NgTemplateOutlet } from '@angular/common';
import { Component, DestroyRef, computed, inject, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { AccountsService } from '../../core/accounts.service';
import { ApiService, describeError } from '../../core/api.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { SessionSummary } from '../../core/models';
import { RealtimeService } from '../../core/realtime.service';
import { sessionLink } from '../../core/session-links';
import {
  ROLE_STATE_LABELS,
  ROLE_STATE_TONE,
  RoleView,
  STATUS_LABELS,
  TASK_STATUSES,
  TakeCandidates,
  TaskStatus,
  TeamFolder,
  TeamTask,
  TeamView,
  columns,
  roleComputer,
  roleStatusLine,
  takeCandidates,
  upsertTask,
} from '../../core/teams';
import { ViewportService } from '../../core/viewport.service';
import { IconComponent } from '../../shared/icon.component';
import { PageHeadComponent, PageState } from '../../shared/page-head.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { NewTaskSheetComponent } from './new-task-sheet.component';
import { TaskSheetComponent } from './task-sheet.component';

/** One team: its roles (state, session, model, budget, why one waits) and
 * its board. A phone follows it, adds tasks, reprioritises and cancels. */
@Component({
  selector: 'mc-team',
  imports: [
    FormsModule,
    NgTemplateOutlet,
    RouterLink,
    IconComponent,
    PageHeadComponent,
    TimeAgoComponent,
    TPipe,
    NewTaskSheetComponent,
    TaskSheetComponent,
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
        </mc-page-head>
        @if (t.brief) {
          <details class="brief">
            <summary class="muted small">{{ "The lead's brief" | t }}</summary>
            <p class="small">{{ t.brief }}</p>
          </details>
        }
        @if (error()) {
          <p class="notice error" role="alert">{{ error() }}</p>
        }

        @if (t.folders?.length) {
          <h2>{{ 'Folders' | t }}</h2>
          <ul class="folders small">
            <li>
              <span class="muted">{{ 'Home folder' | t }}</span>
              <span class="mono wrap">{{ t.project }}</span>
            </li>
            @for (f of t.folders; track f.id) {
              <li>
                <span class="muted">{{ f.title }}</span>
                @if (f.path) {
                  <span class="mono wrap">{{ f.path }}</span>
                  @if (f.machine) {
                    <span class="faint">{{
                      'on {computer}' | t: { computer: f.machineName || f.machine }
                    }}</span>
                  }
                } @else {
                  <span class="faint">{{ 'not set' | t }}</span>
                }
              </li>
            }
          </ul>
        }

        <h2>{{ 'Roles' | t }}</h2>
        <div class="roles">
          @for (r of t.roles; track r.id) {
            <div class="card role">
              <div class="row">
                <strong>{{ r.title }}</strong>
                @if (r.lead) {
                  <span class="badge accent">{{ 'lead' | t }}</span>
                }
                <span [class]="'badge ' + tone(r)" [title]="statusLine(r)">{{
                  stateLabel(r)
                }}</span>
              </div>
              @if (r.sessionId && r.machine?.id) {
                <a class="mono small wrap" [routerLink]="sessionLink(r.sessionId, r.machine.id)">{{
                  r.sessionName
                }}</a>
              } @else if (r.sessionId && !r.machine) {
                <a class="mono small wrap" [routerLink]="['/session', r.sessionId]">{{
                  r.sessionName
                }}</a>
              } @else {
                <span class="mono small faint wrap">{{ r.sessionName }}</span>
              }
              @if (r.machine) {
                <div class="small machine-line">
                  <mc-icon name="monitor" [size]="13" />
                  <span>{{ 'on {computer}' | t: { computer: computerOf(r) } }}</span>
                  @if (r.machine.unreachable) {
                    <span class="badge warn">{{ 'can’t be reached' | t }}</span>
                  }
                </div>
                @if (r.machine.inPlace && r.machine.folder) {
                  <div class="mono small faint wrap">
                    {{ 'works in {folder} there' | t: { folder: r.machine.folder } }}
                  </div>
                }
                @if (r.machine.branch) {
                  <div class="mono small faint wrap">
                    {{ 'its work: {branch}' | t: { branch: r.machine.branch } }}
                  </div>
                }
                @if (r.machine.branchNote) {
                  <div class="small error-line wrap">{{ r.machine.branchNote }}</div>
                }
                @if (r.machine.keptNote) {
                  <div class="small faint wrap">{{ r.machine.keptNote }}</div>
                }
              }
              @if (r.noFolder) {
                <div class="small faint wrap">
                  {{
                    'Not part of this team: {folder} was not set when it started.'
                      | t: { folder: folderOf(t, r.folder)?.title ?? r.folder }
                  }}
                </div>
              } @else if (folderOf(t, r.folder); as f) {
                @if (!r.machine?.inPlace) {
                  <div class="small faint wrap">
                    {{ 'works in {folder}' | t: { folder: f.title } }} ·
                    <span class="mono">{{ f.path }}</span>
                  </div>
                }
              }
              @if (r.state === 'waiting') {
                <div class="small reasons">
                  @for (why of r.waitReasons ?? []; track $index) {
                    <div>{{ why }}</div>
                  }
                  @if (r.waitingSince) {
                    <span class="muted"
                      >{{ 'Waiting||since a time' | t }} <mc-time [ms]="r.waitingSince"
                    /></span>
                  }
                </div>
              }
              @if (r.lastError && (r.state === 'stopped' || r.state === 'notStarted')) {
                <div class="small error-line wrap">{{ r.lastError }}</div>
              }
              <div class="small facts">
                <span
                  >{{ r.model || ('default model' | t)
                  }}{{ r.effort ? ' @ ' + r.effort : '' }}</span
                >
                <span>{{ r.permissionMode }}</span>
                @if (r.budgetUsd) {
                  <span
                    [title]="
                      r.budgetApplied
                        ? ('Applied (--max-budget-usd)' | t)
                        : ('Not applied: the account runs on its plan' | t)
                    "
                    >{{
                      r.budgetApplied
                        ? '$' + r.budgetUsd
                        : ('{amount} (plan)' | t: { amount: '$' + r.budgetUsd })
                    }}</span
                  >
                }
                @if (r.readOnly) {
                  <span>{{ 'read-only' | t }}</span>
                }
                @if (r.account) {
                  <span [title]="'The account it runs under' | t">{{
                    accountName(r.account)
                  }}</span>
                }
                @if (r.foreign) {
                  <span>{{ 'foreign session' | t }}</span>
                }
              </div>
              @if (r.worktree && r.worktreePath) {
                <div class="mono small faint wrap">
                  {{ 'worktree {path}' | t: { path: r.worktreePath } }}
                </div>
              }
              @if (r.paths.length && !r.readOnly) {
                <div class="small faint wrap">
                  {{ 'owns {paths}' | t: { paths: r.paths.join(', ') } }}
                </div>
              }
              <div class="small muted">
                @if (r.currentTask) {
                  {{ 'On task #{id}' | t: { id: r.currentTask } }} ·
                }
                {{ '{n} waiting' | t: { n: r.queuedTasks } }}
                @if (r.guardDenials) {
                  · {{ '{n} guard denials' | t: { n: r.guardDenials } }}
                }
              </div>
              @if (!t.stopped && !r.noFolder) {
                <div class="row actions">
                  @if (r.state === 'running' || r.state === 'idle') {
                    @if (r.foreign) {
                      <button class="btn small" type="button" (click)="release(r)">
                        {{ 'Release role' | t }}
                      </button>
                    } @else {
                      <button class="btn small" type="button" (click)="stopRole(r)">
                        <mc-icon name="stop" [size]="13" /> {{ 'Stop' | t }}
                      </button>
                    }
                  } @else if (r.state !== 'starting') {
                    <button class="btn small" type="button" (click)="startRole(r)">
                      <mc-icon name="play" [size]="13" />
                      {{ r.sessionId ? ('Resume' | t) : ('Start' | t) }}
                    </button>
                    @if (takers().get(r.id); as c) {
                      <select
                        #pick
                        class="take"
                        [attr.aria-label]="
                          'Give the {role} role to a running session' | t: { role: r.title }
                        "
                        [disabled]="busy()"
                        (change)="take(r, pick)"
                      >
                        <option value="" disabled selected>{{ 'Take role…' | t }}</option>
                        @if (c.elsewhere.length) {
                          <optgroup [label]="'Started elsewhere' | t">
                            @for (s of c.elsewhere; track s.id) {
                              <option [value]="s.id">{{ sessionLabel(s) }}</option>
                            }
                          </optgroup>
                        }
                        @if (c.ours.length) {
                          <optgroup [label]="'Run by Mother Claude' | t">
                            @for (s of c.ours; track s.id) {
                              <option [value]="s.id">{{ sessionLabel(s) }}</option>
                            }
                          </optgroup>
                        }
                      </select>
                    }
                  }
                </div>
              }
            </div>
          }
        </div>

        <div class="row board-head">
          <h2>{{ 'Board' | t }}</h2>
          <span class="spacer"></span>
          <button class="btn small primary" type="button" (click)="newOpen.set(true)">
            <mc-icon name="plus" [size]="14" /> {{ 'New task' | t }}
          </button>
        </div>
        @if (viewport.phone()) {
          <label class="field status-pick">
            <span class="field-label">{{ 'Status' | t }}</span>
            <select [ngModel]="status()" (ngModelChange)="status.set($event)">
              @for (s of statuses; track s) {
                <option [value]="s">{{ statusLabel(s) }} ({{ byStatus()[s].length }})</option>
              }
            </select>
          </label>
          <div class="stack">
            @for (task of byStatus()[status()]; track task.id) {
              <ng-container *ngTemplateOutlet="card; context: { $implicit: task }"></ng-container>
            } @empty {
              <p class="muted small">{{ 'Nothing here.' | t }}</p>
            }
          </div>
        } @else {
          <div class="board">
            @for (s of statuses; track s) {
              <section class="column" [attr.aria-label]="statusLabel(s)">
                <h3 class="small">
                  {{ statusLabel(s) }} <span class="faint">{{ byStatus()[s].length }}</span>
                </h3>
                @for (task of byStatus()[s]; track task.id) {
                  <ng-container
                    *ngTemplateOutlet="card; context: { $implicit: task }"
                  ></ng-container>
                }
              </section>
            }
          </div>
        }
        <ng-template #card let-task>
          <button class="card task" type="button" (click)="selected.set(task)">
            <span class="small"
              ><span class="faint">#{{ task.id }}</span> {{ task.title }}</span
            >
            <span class="row chips">
              @if (task.role) {
                <span class="badge">{{ task.role }}</span>
              }
              <span class="badge" [class.warn]="task.priority <= 1">P{{ task.priority }}</span>
              @if (task.blocked) {
                <span class="badge warn">{{ 'blocked' | t }}</span>
              }
              @if (task.escalations) {
                <span class="badge info">{{ 'escalated {n}' | t: { n: task.escalations } }}</span>
              }
            </span>
          </button>
        </ng-template>
      } @else if (loading()) {
        <p class="muted">{{ 'Loading…' | t }}</p>
      } @else {
        <p class="notice error">{{ error() || ('No such team.' | t) }}</p>
      }
    </div>

    @if (team(); as t) {
      <mc-new-task-sheet
        [open]="newOpen()"
        [team]="t"
        (closed)="newOpen.set(false)"
        (created)="created($event)"
      />
      <mc-task-sheet
        [open]="!!selected()"
        [team]="t"
        [task]="selected()"
        (closed)="selected.set(null)"
        (changed)="changed($event)"
      />
    }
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
      .folders {
        list-style: none;
        margin: 0;
        padding: 0;
        display: grid;
        gap: 0.2rem;
      }
      .folders li {
        display: flex;
        flex-wrap: wrap;
        gap: 0.1rem 0.5rem;
        min-width: 0;
      }
      .roles {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(17rem, 1fr));
        gap: 0.6rem;
      }
      .role {
        display: flex;
        flex-direction: column;
        gap: 0.3rem;
        min-width: 0;
      }
      .card + .card {
        margin-top: 0;
      }
      .facts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.2rem 0.6rem;
        color: var(--muted);
      }
      .wrap {
        overflow-wrap: anywhere;
      }
      .actions {
        margin-top: 0.2rem;
      }
      .reasons {
        color: var(--amber);
        overflow-wrap: anywhere;
      }
      .error-line {
        color: var(--red);
      }
      .machine-line {
        display: inline-flex;
        align-items: center;
        gap: 0.3rem;
        color: var(--muted);
        flex-wrap: wrap;
      }
      .take {
        max-width: 11rem;
        font-size: 0.8rem;
        padding: 0.25rem 0.5rem;
        min-height: 0;
      }
      .board-head {
        margin-top: 1.25rem;
      }
      .board-head h2 {
        margin: 0;
      }
      .board {
        display: grid;
        grid-auto-flow: column;
        grid-auto-columns: minmax(13rem, 1fr);
        gap: 0.6rem;
        overflow-x: auto;
        padding-bottom: 0.5rem;
      }
      .column {
        display: flex;
        flex-direction: column;
        gap: 0.4rem;
        min-width: 0;
      }
      .column h3 {
        margin: 0.25rem 0;
        color: var(--muted);
        text-transform: uppercase;
        letter-spacing: 0.04em;
      }
      .status-pick {
        margin: 0.5rem 0;
      }
      .task {
        display: flex;
        flex-direction: column;
        gap: 0.35rem;
        text-align: left;
        width: 100%;
        cursor: pointer;
        color: inherit;
        font: inherit;
        overflow-wrap: anywhere;
      }
      .task:hover {
        border-color: var(--accent);
      }
      .chips {
        gap: 0.25rem;
      }
    `,
  ],
})
export class TeamComponent {
  private api = inject(ApiService);
  private accounts = inject(AccountsService);
  private realtime = inject(RealtimeService);
  private router = inject(Router);
  protected readonly viewport = inject(ViewportService);

  private readonly id = inject(ActivatedRoute).snapshot.paramMap.get('id') ?? '';
  protected readonly team = signal<TeamView | null>(null);
  protected readonly tasks = signal<TeamTask[]>([]);
  protected readonly loading = signal(true);
  protected readonly busy = signal(false);
  /** A stopped team says so beside its name. */
  protected readonly stoppedState = computed<PageState | null>(() =>
    this.team()?.stopped ? { tone: 'warn', text: tr('stopped') } : null,
  );
  protected readonly error = signal('');
  protected readonly newOpen = signal(false);
  protected readonly selected = signal<TeamTask | null>(null);
  protected readonly status = signal<TaskStatus>('todo');
  protected readonly statuses = TASK_STATUSES;

  protected readonly byStatus = computed(() => columns(this.tasks()));
  /** Per role, the running sessions that can take it (roles nobody can take
   * are left out). */
  protected readonly takers = computed(() => {
    const out = new Map<string, TakeCandidates>();
    const t = this.team();
    if (!t) return out;
    const sessions = this.realtime.sessions();
    for (const r of t.roles) {
      const c = takeCandidates(t, r, sessions);
      if (c.elsewhere.length || c.ours.length) out.set(r.id, c);
    }
    return out;
  });

  constructor() {
    void this.load();
    const destroy = inject(DestroyRef);
    this.realtime.teams$.pipe(takeUntilDestroyed(destroy)).subscribe((f) => {
      if (f.team?.id === this.id) this.team.set(f.team);
      if (f.task && f.teamId === this.id) {
        const task = f.task;
        this.tasks.update((list) => upsertTask(list, task));
        if (this.selected()?.id === task.id) this.selected.set(task);
      }
      if (f.removed === this.id) void this.router.navigate(['/teams']);
    });
    this.realtime.refetch$.pipe(takeUntilDestroyed(destroy)).subscribe(() => void this.load());
  }

  protected tone(r: RoleView): string {
    return ROLE_STATE_TONE[r.state] ?? '';
  }

  /** A role session's page: on the computer it runs on. */
  protected readonly sessionLink = sessionLink;

  /** Where a role on another computer runs, in words. */
  /** An account's name, by its id (the id while the list is not read). */
  /** One of the team's folders, by its id. */
  protected folderOf(t: TeamView, id: string | undefined): TeamFolder | undefined {
    return id ? t.folders?.find((f) => f.id === id) : undefined;
  }

  protected accountName(id: string): string {
    return this.accounts.byId(id)?.name ?? id;
  }

  protected computerOf(r: RoleView): string {
    return roleComputer(r);
  }

  protected stateLabel(r: RoleView): string {
    return tr(ROLE_STATE_LABELS[r.state] ?? r.state);
  }

  protected statusLine(r: RoleView): string {
    return roleStatusLine(r);
  }

  protected statusLabel(s: TaskStatus): string {
    return tr(STATUS_LABELS[s]);
  }

  protected async load(): Promise<void> {
    this.loading.set(true);
    try {
      const [team, tasks] = await Promise.all([
        this.api.getTeam(this.id),
        this.api.getTeamTasks(this.id),
      ]);
      this.team.set(team);
      this.tasks.set(tasks.tasks);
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

  protected resume(): void {
    void this.act(() => this.api.resumeTeam(this.id));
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

  /** A session in the list of those that can take a role. */
  protected sessionLabel(s: Pick<SessionSummary, 'id' | 'name'>): string {
    return s.name || s.id.slice(0, 8);
  }

  /** Give a role to the session picked. One Mother Claude runs is restarted
   * as the role's session, so the person is asked first. */
  protected take(r: RoleView, pick: HTMLSelectElement): void {
    const sessionId = pick.value;
    // Back to its prompt: the role's card says who holds it.
    pick.value = '';
    if (!sessionId) return;
    const ours = this.takers()
      .get(r.id)
      ?.ours.find((s) => s.id === sessionId);
    if (
      ours &&
      !confirm(
        tr(
          "Give the {role} role to {session}? Mother Claude restarts that session between turns as the role's session: the same conversation, with the role's model, permission mode and instructions. From then on the team starts and stops it.",
          { role: r.title, session: this.sessionLabel(ours) },
        ),
      )
    ) {
      return;
    }
    void this.act(() => this.api.takeTeamRole(this.id, r.id, sessionId));
  }

  protected created(task: TeamTask): void {
    this.newOpen.set(false);
    this.tasks.update((list) => upsertTask(list, task));
  }

  protected changed(task: TeamTask): void {
    this.tasks.update((list) => upsertTask(list, task));
    this.selected.set(task);
  }
}
