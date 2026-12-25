import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';

import { DEFAULT_ACCOUNT } from '../../core/accounts';
import { ApiService } from '../../core/api.service';
import { CHATGPT_ACCESS } from '../../core/chatgpt';
import { ChatGptService } from '../../core/chatgpt.service';
import {
  deleteErrorText,
  desktopOs,
  normalizeSessionFiles,
  revealLabel,
} from '../../core/delete-data';
import { tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineContext } from '../../core/machine-context';
import { MovesService } from '../../core/moves.service';
import { NowService } from '../../core/now.service';
import { PlanUsageService } from '../../core/plan-usage.service';
import { AccountChipComponent } from '../../shared/account-chip.component';
import { accountKindLabel } from '../../shared/accounts';
import { CapLimitsComponent } from '../../shared/cap-limits.component';
import { capThinking } from '../../shared/caps';
import { ChannelBadgeComponent } from '../../shared/channel-badge.component';
import { ContextMeterComponent } from '../../shared/context-meter.component';
import { CopyButtonComponent } from '../../shared/copy-button.component';
import { CostComponent } from '../../shared/cost.component';
import { IconComponent } from '../../shared/icon.component';
import { MoveCardComponent } from '../../shared/move-card.component';
import { PlanMeterComponent } from '../../shared/plan-meter.component';
import { PlanUsageComponent } from '../../shared/plan-usage.component';
import {
  fastText,
  thinkingEvidence,
  thinkingOffContradicted,
  thinkingSettingText,
  ultracodeUnknownText,
  ultracodeWhen,
} from '../../shared/session-settings';
import { StatusPillComponent } from '../../shared/status-pill.component';
import { SessionPluginsComponent } from './session-plugins.component';
import { SessionSkillsComponent } from './session-skills.component';
import { TimeAgoComponent } from '../../shared/time-ago.component';
import {
  accessLabel,
  channelLabel,
  effortLabel,
  effortSourceText,
  formatTokens,
  modeLabel,
  shortPath,
  surfaceLabel,
  ultracodeLabel,
} from '../../shared/util';
import { SessionContext } from './session-context';

/**
 * Everything known about the session — facts, not actions (docs/
 * UI-REDESIGN.md §6.8): ids, process, where it runs, model, mode, effort,
 * ultracode, thinking and fast mode (each with how it is known), usage and
 * cost, context, timestamps, where its files are (each path copyable, its
 * folder shown on the desktop); the Claude plan's usage; what can be done
 * with it and why not (limits with their fixes); a running session's MCP
 * servers and plugins, with *Reconnect* and *Reload plugins*
 * (`mc-session-plugins`), and its skills, with *Add a skill…*
 * (`mc-session-skills`) — the places for actions here, since they say why a
 * tool or a skill is missing; its moves between computers. A ChatGPT
 * conversation has what it may do and ChatGPT's plan instead, and none of
 * Claude Code's own settings, plugins and costs. What can be done with it is the
 * header's ⋮ menu (continue, rename, move, delete, the terminal view,
 * stop / restart / remove); keys go to the terminal from its view.
 */
@Component({
  selector: 'mc-info-panel',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    AccountChipComponent,
    CapLimitsComponent,
    ChannelBadgeComponent,
    ContextMeterComponent,
    CopyButtonComponent,
    CostComponent,
    IconComponent,
    MoveCardComponent,
    PlanMeterComponent,
    PlanUsageComponent,
    SessionPluginsComponent,
    SessionSkillsComponent,
    StatusPillComponent,
    TimeAgoComponent,
    TPipe,
  ],
  template: `
    @if (ctx.session(); as s) {
      <section class="card">
        <h2 class="first">{{ 'Session' | t }}</h2>
        <dl class="kv">
          <dt>{{ 'Name' | t }}</dt>
          <dd>{{ s.title || s.name || '—' }}</dd>
          <dt>{{ 'Status' | t }}</dt>
          <dd>
            <mc-status-pill [status]="s.status" [live]="s.live" [activity]="s.activity" />
            @if (s.waitingFor) {
              <span class="muted small"> · {{ s.waitingFor }}</span>
            }
          </dd>
          <dt>{{ 'Session id' | t }}</dt>
          <dd class="mono">{{ s.id }} <mc-copy-button [text]="s.id" [label]="'Copy' | t" /></dd>
          <dt>{{ 'Project' | t }}</dt>
          <dd>{{ s.projectName }}</dd>
          <dt>{{ 'Folder' | t }}</dt>
          <dd>
            <span class="mono break" [title]="s.cwd">{{ short(s.cwd) }}</span>
            <mc-copy-button [text]="s.cwd" [label]="'Copy path' | t" [ariaLabel]="copyCwdLabel()" />
          </dd>
          @if (files(); as f) {
            <dt>{{ 'Transcript' | t }}</dt>
            <dd class="path-dd">
              <span class="mono break" [title]="f.transcript">{{ short(f.transcript) }}</span>
              <span class="path-acts">
                <mc-copy-button
                  [text]="f.transcript"
                  [label]="'Copy path' | t"
                  [ariaLabel]="copyTranscriptLabel()"
                />
                @if (machine; as m) {
                  <span class="muted small">{{
                    'Its files are on {name}: show them there.' | t: { name: m.name() }
                  }}</span>
                } @else if (ctx.isDesktop()) {
                  <button
                    class="btn small"
                    type="button"
                    [disabled]="revealing()"
                    (click)="reveal()"
                  >
                    <mc-icon name="folder" [size]="14" /> {{ revealText() }}
                  </button>
                }
              </span>
              @if (revealError()) {
                <span class="error-text small" role="alert">{{ revealError() }}</span>
              }
            </dd>
            @if (f.folder) {
              <dt>{{ 'Session folder' | t }}</dt>
              <dd class="path-dd">
                <span class="mono break" [title]="f.folder">{{ short(f.folder) }}</span>
                <span class="path-acts">
                  <mc-copy-button
                    [text]="f.folder"
                    [label]="'Copy path' | t"
                    [ariaLabel]="copyFolderLabel()"
                  />
                </span>
              </dd>
            }
          }
          <dt>{{ 'Runs in' | t }}</dt>
          <dd>
            {{ surface(s.surface) | t }}
            <mc-channel-badge
              [surface]="s.surface"
              [control]="s.control"
              [session]="s"
              [compact]="true"
            />
          </dd>
          @if (s.kind) {
            <dt>{{ 'Kind' | t }}</dt>
            <dd>{{ s.kind }}</dd>
          }
          @if (s.entrypoint) {
            <dt>{{ 'Entry point' | t }}</dt>
            <dd class="mono">{{ s.entrypoint }}</dd>
          }
          @if (s.account; as a) {
            <dt>{{ 'Claude account' | t }}</dt>
            <dd>
              <mc-account-chip [account]="a" />
              <span class="muted small">{{ kindLabel(a) | t }}</span>
            </dd>
          }
          <dt>{{ 'Owned' | t }}</dt>
          <dd>
            {{ s.owned ? ('Yes: started or taken over by Mother Claude' | t) : ('No' | t) }}
          </dd>
          @if (s.pid) {
            <dt>{{ 'Process' | t }}</dt>
            <dd class="mono">pid {{ s.pid }}{{ s.live ? '' : ' ' + ('(exited)' | t) }}</dd>
          }
          @if (s.jobId) {
            <dt>{{ 'Background job' | t }}</dt>
            <dd class="mono">{{ s.jobId }}</dd>
          }
          @if (s.tmuxPane) {
            <dt>{{ 'tmux pane' | t }}</dt>
            <dd class="mono">{{ s.tmuxPane }}</dd>
          }
          @if (s.version) {
            <dt>Claude Code</dt>
            <dd>{{ s.version }}</dd>
          }
          @if (s.cliName && s.cliName !== s.name) {
            <dt>{{ 'CLI name' | t }}</dt>
            <dd class="mono">{{ s.cliName }}</dd>
          }
          @if (s.gitBranch) {
            <dt>{{ 'Branch' | t }}</dt>
            <dd class="mono">{{ s.gitBranch }}</dd>
          }
          @if (s.prLink) {
            <dt>{{ 'Pull request' | t }}</dt>
            <dd>
              <a [href]="s.prLink.url" target="_blank" rel="noopener noreferrer"
                >{{ s.prLink.repo ? s.prLink.repo + ' ' : '' }}#{{ s.prLink.number }}</a
              >
            </dd>
          }
          @if (s.remoteControl) {
            <dt>Remote Control</dt>
            <dd>{{ 'On (also reachable from the Claude app)' | t }}</dd>
          }
          <dt>{{ 'Started' | t }}</dt>
          <dd><mc-time [ms]="s.startedAt" />{{ s.startedAt ? '' : '—' }}</dd>
          <dt>{{ 'Last activity' | t }}</dt>
          <dd><mc-time [ms]="s.lastActivityAt" />{{ s.lastActivityAt ? '' : '—' }}</dd>
          <dt>{{ 'Messages' | t }}</dt>
          <dd>{{ s.messageCount }}</dd>
          @if (s.lastError; as err) {
            <dt>{{ 'Last error' | t }}</dt>
            <dd class="error-text">{{ err.kind }}: {{ err.text }} · <mc-time [ms]="err.at" /></dd>
          }
        </dl>
      </section>

      <section class="card">
        <h2 class="first">{{ 'Model and usage' | t }}</h2>
        <dl class="kv">
          <dt>{{ 'Model' | t }}</dt>
          <dd>
            {{ s.model?.label || '—' }} <span class="mono muted small">{{ s.model?.id }}</span>
          </dd>
          @if (ctx.chatGpt()) {
            <dt>{{ 'What ChatGPT may do' | t }}</dt>
            <dd class="how-dd">
              {{ access(s.access) }}
              <span class="muted small"><span class="dot">· </span>{{ accessHint() }}</span>
            </dd>
          } @else {
            <dt>{{ 'Permission mode' | t }}</dt>
            <dd>{{ mode(s.permissionMode) | t }}</dd>
          }
          <dt>{{ 'Effort' | t }}</dt>
          <dd class="how-dd">
            @if (s.effort) {
              {{ effort(s.effort) | t }}
              @if (effortHow()) {
                <span class="muted small"><span class="dot">· </span>{{ effortHow() }}</span>
              }
            } @else if (s.effortSource === 'applied') {
              {{ 'None' | t }}
              <span class="muted small"
                ><span class="dot">· </span>{{ 'this model has no effort levels' | t }}</span
              >
            } @else {
              <span class="muted">{{ 'Not reported' | t }}</span>
            }
          </dd>
          @if (!ctx.chatGpt()) {
            <dt>Ultracode</dt>
            <dd class="how-dd">
              @if (s.ultracode) {
                {{ ultracodeLabel(s.ultracode) | t }}
                @if (ultracodeHow()) {
                  <span class="muted small"><span class="dot">· </span>{{ ultracodeHow() }}</span>
                }
              } @else {
                <span class="muted">{{ s.live ? ('Unknown' | t) : ('Not recorded' | t) }}</span>
                @if (ultracodeUnknownHow()) {
                  <span class="muted small"
                    ><span class="dot">· </span>{{ ultracodeUnknownHow() }}</span
                  >
                }
              }
            </dd>
            <dt>{{ 'Thinking' | t }}</dt>
            <dd class="stack-dd">
              <span>
                @if (s.thinking) {
                  {{ thinkingSetting() }}
                } @else if (thinkingSwitchable()) {
                  {{ "Claude Code's default" | t }}
                  <span class="muted">{{ '(not reported)' | t }}</span>
                } @else {
                  <span class="muted">{{ 'Not reported' | t }}</span>
                }
              </span>
              <span class="muted small">{{ thinkingUsed() }}</span>
            </dd>
            <dt>{{ 'Fast mode' | t }}</dt>
            <dd class="how-dd">
              @if (s.fast) {
                {{ 'On' | t }}
                <span class="muted small"><span class="dot">· </span>{{ fastHow() }}</span>
              } @else {
                <span class="muted">{{ 'Not seen' | t }}</span>
              }
            </dd>
            <dt>{{ 'Cost' | t }}</dt>
            <dd>
              <mc-cost [usd]="s.costUsd" [final]="!!s.costFinal" />
              <span class="muted small">{{
                ' ' +
                  (s.costFinal
                    ? ('(reported by Claude)' | t)
                    : s.costEstimated
                      ? ('(estimated: some requests ran in another speed tier or had no known price)'
                        | t)
                      : ('(estimated)' | t))
              }}</span>
            </dd>
          }
          <dt>{{ 'Input' | t }}</dt>
          <dd>{{ '{n} tokens' | t: { n: tokens(s.usage.input) } }}</dd>
          <dt>{{ 'Output' | t }}</dt>
          <dd>{{ '{n} tokens' | t: { n: tokens(s.usage.output) } }}</dd>
          <dt>{{ 'Cache reads' | t }}</dt>
          <dd>{{ '{n} tokens' | t: { n: tokens(s.usage.cacheRead) } }}</dd>
          <dt>{{ 'Cache writes' | t }}</dt>
          <dd>{{ '{n} tokens' | t: { n: tokens(s.usage.cacheWrite) } }}</dd>
          @if (s.usagePartial) {
            <dt>{{ 'Totals' | t }}</dt>
            <dd class="muted small">
              {{ 'Still counting: older parts of the transcript are being read.' | t }}
            </dd>
          }
          @if (s.context; as c) {
            <dt>{{ 'Context' | t }}</dt>
            <dd><mc-context-meter class="wide" [context]="c" [compact]="false" /></dd>
          }
        </dl>
      </section>

      @if (ctx.chatGpt()) {
        @if (chatGptPlan(); as p) {
          <section class="card">
            <h2 class="first">{{ 'Plan usage' | t }}</h2>
            <p class="muted small plan-lede">
              {{
                'Your ChatGPT plan: the ChatGPT app uses it too, and pictures use more of it than text.'
                  | t
              }}
            </p>
            <div class="meters">
              @for (w of p.windows; track w.key) {
                <mc-plan-meter [window]="w" />
              }
            </div>
          </section>
        }
      } @else if (!machine && plan.availableOf(planAccount())) {
        <section class="card">
          <h2 class="first">{{ 'Plan usage' | t }}</h2>
          <p class="muted small plan-lede">
            @if (s.account; as a) {
              {{
                'The plan of {name}: every session on this account shares it.' | t: { name: a.name }
              }}
            } @else {
              {{ 'Your Claude plan: every session on this account shares it.' | t }}
            }
          </p>
          <mc-plan-usage [account]="planAccount()" />
        </section>
      }

      <section class="card">
        <h2 class="first">{{ 'From here you can' | t }}</h2>
        <p class="muted small">{{ channel(s.control.channel) }}.</p>
        <mc-cap-limits [session]="s" />
      </section>

      @if (!ctx.chatGpt()) {
        <mc-session-skills />
      }
      @if (s.live && !ctx.chatGpt()) {
        <mc-session-plugins />
      }

      @if (sessionMoves().length) {
        <section class="card">
          <h2 class="first">{{ 'Moves between computers' | t }}</h2>
          <div class="moves">
            @for (e of sessionMoves(); track (e.at ?? '') + e.move.id) {
              <mc-move-card [entry]="e" />
            }
          </div>
        </section>
      }
    }
  `,
  styles: [
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
        padding: 0.5rem 0 1rem;
      }
      .moves {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
      }
      .moves mc-move-card + mc-move-card {
        padding-top: 0.75rem;
        border-top: 1px solid var(--border);
      }
      .card + .card {
        margin-top: 0;
      }
      h2.first {
        margin-top: 0;
      }
      .kv dd {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.35rem;
      }
      .kv dd.path-dd {
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        gap: 0.3rem;
        min-width: 0;
      }
      .path-acts {
        display: flex;
        flex-wrap: wrap;
        gap: 0.3rem;
      }
      .kv dd.stack-dd {
        flex-direction: column;
        align-items: flex-start;
        gap: 0.1rem;
      }
      /* Phones: how a value is known goes under it, not after a dot. */
      @media (max-width: 767px) {
        .kv dd.how-dd {
          flex-direction: column;
          align-items: flex-start;
          gap: 0.1rem;
        }
        .how-dd .dot {
          display: none;
        }
      }
      .plan-lede {
        margin: -0.25rem 0 0.85rem;
      }
      .meters {
        display: flex;
        flex-direction: column;
        gap: 0.6rem;
      }
      .grow {
        flex: 1;
        min-width: 0;
        overflow-wrap: anywhere;
      }
    `,
  ],
})
export class InfoPanelComponent {
  protected readonly ctx = inject(SessionContext);
  /** Another computer's session (none: this computer's). */
  protected readonly machine = inject(MachineContext, { optional: true });
  private api = inject(ApiService);
  private clock = inject(NowService);
  private moves = inject(MovesService);
  private chatGpt = inject(ChatGptService);
  protected readonly plan = inject(PlanUsageService);
  /** Its moves between computers (docs/PLAN-MACHINES.md §5.8), the latest
   * few. */
  protected readonly sessionMoves = computed(() => this.moves.history(this.ctx.id()).slice(0, 5));

  /** Whose plan this session uses (the Default's when it names none). */
  protected readonly planAccount = computed(
    () => this.ctx.session()?.account?.id ?? DEFAULT_ACCOUNT,
  );
  /** Where its files are on the Mac (docs/ACCOUNTS.md §14.1). */
  protected readonly files = computed(() => normalizeSessionFiles(this.ctx.detail()?.files));
  /** "Show in Finder", "Show in File Explorer", "Show in folder" (the
   * desktop's own window: its user agent names its system). */
  protected readonly revealText = computed(() => tr(revealLabel(desktopOs(navigator.userAgent))));
  /** What the path copy buttons say to a screen reader. */
  protected readonly copyCwdLabel = computed(() => tr("Copy the project folder's path"));
  protected readonly copyTranscriptLabel = computed(() => tr("Copy the transcript's path"));
  protected readonly copyFolderLabel = computed(() => tr("Copy the session folder's path"));
  protected readonly revealing = signal(false);
  protected readonly revealError = signal('');
  protected readonly kindLabel = accountKindLabel;

  protected readonly effortHow = computed(() =>
    tr(effortSourceText(this.ctx.session()?.effortSource)),
  );
  /** ChatGPT's plan on the computer this session runs on, once read. */
  protected readonly chatGptPlan = computed(() => {
    const usage = this.chatGpt.view()?.usage;
    return usage?.available ? usage : null;
  });
  protected readonly access = accessLabel;
  protected readonly accessHint = computed(() => {
    const now = this.ctx.session()?.access;
    return tr(CHATGPT_ACCESS.find((a) => a.value === now)?.hint ?? '');
  });

  constructor() {
    effect(() => {
      if (this.ctx.chatGpt()) untracked(() => this.chatGpt.ensureLoaded());
    });
  }

  /** Desktop: the transcript, selected in the file manager. */
  protected async reveal(): Promise<void> {
    const id = this.ctx.id();
    if (!id || this.revealing()) return;
    this.revealing.set(true);
    this.revealError.set('');
    try {
      await this.api.revealSession(id);
    } catch (e) {
      this.revealError.set(deleteErrorText(e));
    } finally {
      this.revealing.set(false);
    }
  }
  protected readonly ultracodeHow = computed(() => {
    const s = this.ctx.session();
    if (!s) return '';
    if (s.ultracode === 'unavailable') {
      return tr(
        "requested, but this model or workspace can't run it; it comes back on once it can",
      );
    }
    return ultracodeWhen(s, this.clock.now());
  });
  /** Why ultracode isn't known, and when it will be. */
  protected readonly ultracodeUnknownHow = computed(() => {
    const s = this.ctx.session();
    return s ? ultracodeUnknownText(s, this.clock.now()) : '';
  });
  protected readonly thinkingSetting = computed(() => {
    const s = this.ctx.session();
    if (!s) return '';
    // "Off (at launch)" when the session has thought since is stale.
    const setting = thinkingSettingText(s);
    return thinkingOffContradicted(s) ? tr('{setting}, but used since', { setting }) : setting;
  });
  /** An owned session whose thinking nobody set yet: its header offers on
   * or off. */
  protected readonly thinkingSwitchable = computed(() => {
    const s = this.ctx.session();
    return !!s?.live && capThinking(s.control);
  });
  protected readonly fastHow = computed(() => {
    const s = this.ctx.session();
    return s ? fastText(s) : '';
  });
  protected readonly thinkingUsed = computed(() => {
    const s = this.ctx.session();
    return s ? thinkingEvidence(s, this.clock.now()) : '';
  });

  protected readonly short = shortPath;
  protected readonly surface = surfaceLabel;
  protected readonly mode = modeLabel;
  protected readonly effort = effortLabel;
  protected readonly ultracodeLabel = ultracodeLabel;
  protected readonly tokens = formatTokens;
  protected readonly channel = (c: string) =>
    c === 'owned' ? tr('Full control: everything works from here') : tr(channelLabel(c));
}
