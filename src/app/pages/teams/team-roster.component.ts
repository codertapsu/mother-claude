import { Component, computed, inject, input, output } from '@angular/core';
import { RouterLink } from '@angular/router';

import { AccountsService } from '../../core/accounts.service';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { SessionSummary } from '../../core/models';
import { NowService } from '../../core/now.service';
import { RealtimeService } from '../../core/realtime.service';
import { sessionLink } from '../../core/session-links';
import {
  AwaitedAnswer,
  QUIET_SHOWN_AFTER_MS,
  ROLE_PAUSED_LABELS,
  ROLE_STATE_TONE,
  RoleView,
  SILENT_SHOWN_AFTER_MS,
  TakeCandidates,
  TeamFolder,
  TeamTask,
  TeamView,
  machineWords,
  roleComputer,
  roleStateWords,
  roleStatusLine,
  takeCandidates,
} from '../../core/teams';
import { IconComponent } from '../../shared/icon.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import { resetClock } from '../../shared/util';

/** A role given to a running session (`TeamRosterComponent.take`). */
export interface RoleTaken {
  role: RoleView;
  sessionId: string;
}

/**
 * The team page's roster: the team's folders and a card per role — its
 * state, how a pause holds it, session, computer, folder, model, why it
 * waits, whether Mother Claude asked it for its result, how long it has sat
 * quiet with work of its own or silent in its turn — with what can be done
 * to it (start, stop, release, give it to a running session, change it; a
 * paused team starts nothing). The page does the actions it asks for, and
 * focuses a role's card (`data-role`) to show what a stalled need is about.
 */
@Component({
  selector: 'mc-team-roster',
  imports: [RouterLink, IconComponent, TimeAgoComponent, TPipe],
  template: `
    @let t = team();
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
        <div class="card role" tabindex="-1" [attr.data-role]="r.id">
          <div class="row">
            <strong>{{ r.title }}</strong>
            @if (r.lead) {
              <span class="badge accent">{{ 'lead' | t }}</span>
            }
            <span [class]="'badge ' + tone(r)" [title]="statusLine(r)">{{ stateLabel(r) }}</span>
            @if (r.paused) {
              <span class="badge warn" [attr.data-paused]="r.paused" [title]="pausedTitle(r)">{{
                pausedLabel(r)
              }}</span>
            }
            <span class="spacer"></span>
            <button
              class="btn small ghost icon"
              type="button"
              name="change-role"
              [disabled]="busy()"
              [title]="'Change the {role} role' | t: { role: r.title }"
              [attr.aria-label]="'Change the {role} role' | t: { role: r.title }"
              (click)="changeRole.emit(r)"
            >
              <mc-icon name="edit" [size]="13" />
            </button>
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
            @if (r.placed) {
              <div class="small faint wrap">{{ r.placed }}</div>
            }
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
          @if (r.wants && !r.machine && !r.sessionId) {
            <div class="small faint wrap">
              {{ 'Runs on {computer}, chosen as it starts' | t: { computer: wants(r) } }}
            </div>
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
          @if (r.handing) {
            <div class="small muted handing">
              {{
                'The code of task #{id} is on its way to {computer}'
                  | t: { id: r.handing, computer: computerOf(r) }
              }}
            </div>
          }
          @if (askedAt(r); as at) {
            <div class="small warn-line asked">
              {{ 'Asked for its result||at a time' | t }} <mc-time [ms]="at" />
            </div>
          }
          @for (a of r.awaits ?? []; track a.session + a.since) {
            <div class="small awaits wrap">
              <a [routerLink]="sessionLink(a.session, a.machine)">{{ awaitsText(a) }}</a>
              <span class="muted"> · <mc-time mode="elapsed" [ms]="a.since" /></span>
              @if (a.question) {
                <div class="faint">“{{ a.question }}”</div>
              }
            </div>
          }
          @if (silent(r)) {
            <div class="small warn-line quiet">
              {{ 'No sign of life in its turn for' | t }}
              <mc-time mode="elapsed" [ms]="r.silentSince" />
            </div>
          } @else if (quiet(r)) {
            <div class="small muted quiet">
              {{ 'Quiet with work of its own for' | t }}
              <mc-time mode="elapsed" [ms]="r.quietSince" />
            </div>
          }
          @if (r.standIn) {
            <div class="small stand-in wrap">
              <span>{{ standsIn(r) }}</span>
              <button
                class="btn small"
                type="button"
                name="keep-claude"
                [disabled]="busy()"
                [title]="'It stays Claude’s, also once ChatGPT has room again' | t"
                (click)="keepClaude.emit(r)"
              >
                {{ 'Keep Claude' | t }}
              </button>
            </div>
          }
          @if (r.lastError && (r.state === 'stopped' || r.state === 'notStarted')) {
            <div class="small error-line wrap">{{ r.lastError }}</div>
          }
          <div class="small facts">
            @if (r.assistant === 'chatgpt') {
              <span class="badge" data-role="chatgpt" [title]="'ChatGPT runs it' | t">ChatGPT</span>
              <span
                >{{ r.model || ('its own model' | t) }}{{ r.effort ? ' @ ' + r.effort : '' }}</span
              >
            } @else {
              <span
                >{{ r.model || ('By your rules' | t) }}{{ r.effort ? ' @ ' + r.effort : '' }}</span
              >
              <span>{{ r.permissionMode }}</span>
            }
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
              <span [title]="'The account it runs under' | t">{{ accountName(r.account) }}</span>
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
                  <button class="btn small" type="button" (click)="release.emit(r)">
                    {{ 'Release role' | t }}
                  </button>
                } @else {
                  <button class="btn small" type="button" (click)="stopRole.emit(r)">
                    <mc-icon name="stop" [size]="13" /> {{ 'Stop' | t }}
                  </button>
                }
              } @else if (r.state !== 'starting' && !t.paused) {
                <button class="btn small" type="button" (click)="startRole.emit(r)">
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
                    (change)="taken(r, pick)"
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
  `,
  styles: [
    `
      :host {
        display: block;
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
      /* Shown from a need: what it is about. */
      .role:focus {
        outline: 2px solid var(--accent);
        outline-offset: 2px;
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
      .warn-line {
        color: var(--amber);
      }
      .stand-in {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.2rem 0.5rem;
        color: var(--amber);
      }
      .awaits a {
        color: inherit;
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
      /* On a phone the roster is an indented list, below what needs you. */
      @media (max-width: 767px) {
        .roles {
          display: flex;
          flex-direction: column;
          gap: 0.7rem;
        }
        .role {
          border: none;
          border-left: 2px solid var(--border-strong);
          border-radius: 0;
          background: none;
          box-shadow: none;
          padding: 0.1rem 0 0.1rem 0.75rem;
        }
      }
    `,
  ],
})
export class TeamRosterComponent {
  private accounts = inject(AccountsService);
  private realtime = inject(RealtimeService);
  private clock = inject(NowService);

  readonly team = input.required<TeamView>();
  /** Its board's tasks: a role's own says whether it was asked for its
   * result. */
  readonly tasks = input<readonly TeamTask[]>([]);
  /** An action of the page's is under way. */
  readonly busy = input(false);
  readonly startRole = output<RoleView>();
  readonly stopRole = output<RoleView>();
  readonly keepClaude = output<RoleView>();
  readonly release = output<RoleView>();
  readonly take = output<RoleTaken>();
  /** Change a role (the team's template, that role shown first). */
  readonly changeRole = output<RoleView>();

  /** Per role, the running sessions that can take it (roles nobody can take
   * are left out). */
  protected readonly takers = computed(() => {
    const out = new Map<string, TakeCandidates>();
    const t = this.team();
    const sessions = this.realtime.sessions();
    for (const r of t.roles) {
      const c = takeCandidates(t, r, sessions);
      if (c.elsewhere.length || c.ours.length) out.set(r.id, c);
    }
    return out;
  });

  /** A role session's page: on the computer it runs on. */
  protected readonly sessionLink = sessionLink;

  protected tone(r: RoleView): string {
    return ROLE_STATE_TONE[r.state] ?? '';
  }

  /** When Mother Claude asked the role for the result of the task it is
   * on, its session having stopped without one. */
  protected askedAt(r: RoleView): number | undefined {
    if (r.currentTask === undefined) return undefined;
    return this.tasks().find((x) => x.id === r.currentTask)?.resultAskedAt;
  }

  /** Whose answer it waits for. */
  protected awaitsText(a: AwaitedAnswer): string {
    const who = { name: a.name || tr('another session'), computer: a.computer ?? '' };
    return a.computer
      ? tr('Waits for the answer of “{name}” on {computer}', who)
      : tr('Waits for the answer of “{name}”', who);
  }

  /** That Claude has it for now, and until when. */
  protected standsIn(r: RoleView): string {
    const time = resetClock(r.standIn?.until);
    return time
      ? tr('ChatGPT’s plan is used up: Claude has it until {time}.', { time })
      : tr('ChatGPT’s plan is used up: Claude has it for now.');
  }

  /** Its session has given no sign of life in its turn for a while. */
  protected silent(r: RoleView): boolean {
    return r.silentSince !== undefined && this.clock.now() - r.silentSince >= SILENT_SHOWN_AFTER_MS;
  }

  /** Its session has sat quiet with work of its own for a while. */
  protected quiet(r: RoleView): boolean {
    return r.quietSince !== undefined && this.clock.now() - r.quietSince >= QUIET_SHOWN_AFTER_MS;
  }

  /** One of the team's folders, by its id. */
  protected folderOf(t: TeamView, id: string | undefined): TeamFolder | undefined {
    return id ? t.folders?.find((f) => f.id === id) : undefined;
  }

  /** An account's name, by its id (the id while the list is not read). */
  protected accountName(id: string): string {
    return this.accounts.byId(id)?.name ?? id;
  }

  /** Where a role on another computer runs, in words. */
  protected computerOf(r: RoleView): string {
    return roleComputer(r);
  }

  /** What the computer it is to run on must be. */
  protected wants(r: RoleView): string {
    return machineWords(r.wants);
  }

  protected stateLabel(r: RoleView): string {
    return roleStateWords(r);
  }

  /** How a pause holds its session, as a badge. */
  protected pausedLabel(r: RoleView): string {
    return r.paused ? tr(ROLE_PAUSED_LABELS[r.paused] ?? r.paused) : '';
  }

  protected pausedTitle(r: RoleView): string {
    switch (r.paused) {
      case 'pausing':
        return tr('It pauses once its step is done');
      case 'told':
        return tr(
          'Mother Claude can’t pause this session: it was told to stop between steps, and is told when the team goes on',
        );
      default:
        return tr('A pause holds its session: it is told what stopped when it goes on');
    }
  }

  protected statusLine(r: RoleView): string {
    return roleStatusLine(r);
  }

  /** A session in the list of those that can take a role. */
  protected sessionLabel(s: Pick<SessionSummary, 'id' | 'name'>): string {
    return s.name || s.id.slice(0, 8);
  }

  /** Give a role to the session picked. One Mother Claude runs is restarted
   * as the role's session, so the person is asked first. */
  protected taken(r: RoleView, pick: HTMLSelectElement): void {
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
    this.take.emit({ role: r, sessionId });
  }
}
