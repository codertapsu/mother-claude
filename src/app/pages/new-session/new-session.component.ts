import {
  Component,
  computed,
  effect,
  inject,
  linkedSignal,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';

import { accountCanRun } from '../../core/accounts';
import { AccountsService } from '../../core/accounts.service';
import { ApiError, ApiService, errorMessage } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { goesToClaude } from '../../core/chatgpt';
import { ChatGptPlacesService } from '../../core/chatgpt-places.service';
import { ChatGptService } from '../../core/chatgpt.service';
import { DefaultsService } from '../../core/defaults.service';
import { computerNoun, tr } from '../../core/i18n/i18n';
import { TPipe } from '../../core/i18n/t.pipe';
import { MachineScopes } from '../../core/machine-scope';
import { grantedByPeer } from '../../core/machines';
import { MachinesService } from '../../core/machines.service';
import { AccountView, ImageAttachment, ProjectInfo, SessionSummary } from '../../core/models';
import { HostOs, folderExample } from '../../core/paths';
import { RealtimeService } from '../../core/realtime.service';
import { usedUpNotice } from '../../core/resources';
import { sessionLink } from '../../core/session-links';
import { accountErrorText, cannotRunReason } from '../../shared/accounts';
import { ChatGptOptionsComponent } from '../../shared/chatgpt-options.component';
import { IconComponent } from '../../shared/icon.component';
import { MAX_IMAGES, prepareImage } from '../../shared/images';
import { LaunchOptionsComponent } from '../../shared/launch-options.component';
import { PageHeadComponent } from '../../shared/page-head.component';
import { RelativeTimePipe } from '../../shared/time.pipes';
import { sessionName, shortPath } from '../../shared/util';
import { ChatGptCardComponent } from '../accounts/chatgpt-card.component';
import { ChatGptAppSheetComponent } from './chatgpt-app-sheet.component';

interface Attachment extends ImageAttachment {
  name: string;
  /** data: URL for the thumbnail. */
  preview: string;
}

/** Another computer a session can start on. */
interface Where {
  id: string;
  name: string;
  /** Its name, and why it can't be picked when it can't. */
  label: string;
  os: HostOs;
  /** Online, and it lets this computer drive its sessions. */
  ready: boolean;
}

/** What was written on the ChatGPT page before *Choose a project…*. */
function wordsBrought(): string {
  const words = (history.state as { words?: unknown } | null)?.words;
  return typeof words === 'string' ? words : '';
}

/**
 * Start an owned session: pick a project (recent projects from the server;
 * the desktop may also type any path), the Claude account (while there are
 * several: the project's, else the default for new sessions, unless picked
 * here), model / effort / permission mode, a first prompt and optional
 * images.
 *
 * While other computers are paired (and Machines is on), *Where* picks the
 * computer it starts on (docs/PLAN-MACHINES.md §6.4; `?machine=<id>`
 * preselects one): its projects come from it, and the session starts there
 * under its own account for the folder — through this computer's proxy.
 *
 * Where any of the user's computers has ChatGPT (docs/CHATGPT.md),
 * *Assistant* picks who it is with (`?assistant=chatgpt` preselects
 * ChatGPT): a ChatGPT conversation has ChatGPT's own options and no account,
 * starts on the computer that has it unless another is picked, and may be
 * about no project. *Go on with a conversation from the ChatGPT app…* brings
 * one of the app's in.
 *
 * *Work with ChatGPT on this…* on a session's page opens it with
 * `?about=<session>` (`&on=<computer>` for another computer's): the first
 * message then says which session to ask, and by which tool.
 */
@Component({
  selector: 'mc-new-session',
  imports: [
    ChatGptAppSheetComponent,
    ChatGptCardComponent,
    ChatGptOptionsComponent,
    FormsModule,
    IconComponent,
    LaunchOptionsComponent,
    PageHeadComponent,
    RelativeTimePipe,
    TPipe,
  ],
  template: `
    <div class="page narrow">
      <mc-page-head
        [heading]="'New session' | t"
        [lede]="
          'A session started here is one Mother Claude runs: full control from this device and your phone.'
            | t
        "
        help="new-session"
      />

      @if (chatGptAnywhere() || chatGpt()) {
        <section class="card">
          <h2 class="first">{{ 'Assistant' | t }}</h2>
          <div class="wheres" role="radiogroup" [attr.aria-label]="'Assistant' | t">
            <button
              type="button"
              role="radio"
              class="where who"
              [class.on]="!chatGpt()"
              [attr.aria-checked]="!chatGpt()"
              (click)="pickAssistant('claude')"
            >
              <span class="wname">Claude</span>
              <span class="whint">{{ 'Your code, your tools, Claude Code' | t }}</span>
            </button>
            <button
              type="button"
              role="radio"
              class="where who"
              [class.on]="chatGpt()"
              [attr.aria-checked]="chatGpt()"
              (click)="pickAssistant('chatgpt')"
            >
              <span class="wname">ChatGPT</span>
              <span class="whint">{{ 'Writing, pictures, a second opinion' | t }}</span>
            </button>
          </div>
          @if (chatGpt() && chatGptReady() && !target()) {
            <button class="btn ghost small bring" type="button" (click)="bringing.set(true)">
              <mc-icon name="download" [size]="14" />
              {{ 'Go on with a conversation from the ChatGPT app…' | t }}
            </button>
          }
        </section>
      }

      @if (chatGptUsedUp(); as words) {
        <p class="notice warn small" data-role="used-up">{{ words }}</p>
      }
      @if (chatGpt() && !chatGptReady()) {
        <!-- Turned off, signed out: what it needs, where it is changed. -->
        @if (target(); as t) {
          <p class="notice warn small">
            {{
              (chatGptAsking()
                ? 'Asking {name} about ChatGPT…'
                : chatGptThere()
                  ? 'ChatGPT is not ready on {name}: see Accounts there.'
                  : 'ChatGPT is not on {name}: choose Claude, or another computer.'
              ) | t: { name: t.name }
            }}
          </p>
        } @else {
          <mc-chatgpt-card />
        }
      }

      @if (wheres().length) {
        <section class="card">
          <h2 class="first">{{ 'Where' | t }}</h2>
          <div class="wheres" role="radiogroup" [attr.aria-label]="'Where' | t">
            <button
              type="button"
              role="radio"
              class="where"
              [class.on]="!where()"
              [attr.aria-checked]="!where()"
              (click)="pickWhere('')"
            >
              <mc-icon name="monitor" [size]="16" />
              <span>{{ 'This {computer}' | t: { computer: computer() } }}</span>
            </button>
            @for (w of wheres(); track w.id) {
              <button
                type="button"
                role="radio"
                class="where"
                [class.on]="where() === w.id"
                [attr.aria-checked]="where() === w.id"
                [disabled]="!w.ready"
                (click)="pickWhere(w.id)"
              >
                <mc-icon name="monitor" [size]="16" />
                <span>{{ w.label }}</span>
              </button>
            }
          </div>
          @if (target(); as t) {
            <p class="field-hint">
              {{
                (chatGpt()
                  ? sentThere()
                    ? 'ChatGPT is on {name}: it starts there, on the ChatGPT plan signed in there, and you drive it from here.'
                    : 'It starts on {name}, on the ChatGPT plan there, and you drive it from here.'
                  : 'It starts on {name}, under its account for the folder, and you drive it from here.'
                ) | t: { name: t.name }
              }}
            </p>
          }
        </section>
      }

      <section class="card">
        <h2 class="first">{{ 'Project' | t }}</h2>
        @if (projects().length > 6) {
          <input
            type="search"
            class="filter"
            [placeholder]="'Filter projects' | t"
            [attr.aria-label]="'Filter projects' | t"
            [ngModel]="projectQuery()"
            (ngModelChange)="projectQuery.set($event)"
          />
        }
        <div class="projects" role="radiogroup" [attr.aria-label]="'Project' | t">
          @if (freeFolder(); as folder) {
            <button
              type="button"
              role="radio"
              class="project none"
              [class.on]="free()"
              [attr.aria-checked]="free()"
              (click)="pickProject('')"
            >
              <mc-icon name="file" [size]="16" />
              <span class="pmain">
                <span class="pname">{{ 'No project' | t }}</span>
                <span class="ppath">{{ short(folder) }}</span>
              </span>
            </button>
          }
          @for (p of shownProjects(); track p.path) {
            <button
              type="button"
              role="radio"
              class="project"
              [class.on]="cwd() === p.path"
              [attr.aria-checked]="cwd() === p.path"
              (click)="pickProject(p.path)"
            >
              <mc-icon name="folder" [size]="16" />
              <span class="pmain">
                <span class="pname">{{ p.name }}</span>
                <span class="ppath">{{ short(p.path) }}</span>
              </span>
              @if (p.lastActivityAt) {
                <span class="pwhen">{{ p.lastActivityAt | relTime }}</span>
              }
            </button>
          } @empty {
            <p class="muted small">
              {{
                loadingProjects() ? ('Loading projects…' | t) : ('No recent projects found.' | t)
              }}
            </p>
          }
        </div>
        @if (isDesktop()) {
          <label class="field path">
            @if (target(); as t) {
              <span class="field-label">{{ 'Or any folder on {name}' | t: { name: t.name } }}</span>
            } @else {
              <span class="field-label">{{ 'Or any folder on this computer' | t }}</span>
            }
            <input
              [ngModel]="cwd()"
              (ngModelChange)="pickProject($event)"
              [placeholder]="cwdPlaceholder()"
              spellcheck="false"
              autocapitalize="off"
            />
          </label>
        }
      </section>

      <!-- This computer's accounts: another computer runs it under its own. -->
      @if (accounts.multi() && !target() && !chatGpt()) {
        <section class="card">
          <h2 class="first">{{ 'Account' | t }}</h2>
          <label class="field">
            <span class="field-label">{{ 'Runs under' | t }}</span>
            <select [ngModel]="account()" (ngModelChange)="account.set($event)">
              @for (a of accounts.list(); track a.id) {
                <option [value]="a.id" [disabled]="!canRun(a)">{{ accountOption(a) }}</option>
              }
            </select>
          </label>
          <p class="field-hint">{{ accountHint() }}</p>
          @if (accountWarning(); as w) {
            <p class="notice warn small">{{ w }}</p>
          }
        </section>
      }

      <section class="card">
        <h2 class="first">{{ 'Options' | t }}</h2>
        <!-- Kept while the other one shows: what was chosen stays chosen. -->
        @if (chatGptSeen()) {
          <mc-chatgpt-options [service]="chatGptService()" [hidden]="!chatGpt()" />
        }
        <mc-launch-options
          [hidden]="chatGpt()"
          [service]="defaultsService()"
          [account]="target() ? '' : account()"
        />
      </section>

      <section class="card">
        <label class="field">
          <span class="field-label">{{ (chatGpt() ? 'First message' : 'First prompt') | t }}</span>
          <textarea
            rows="5"
            [ngModel]="prompt()"
            (ngModelChange)="prompt.set($event)"
            [placeholder]="
              chatGpt()
                ? ('What do you want ChatGPT to do? The conversation begins with it.' | t)
                : ('Describe what {assistant} should do… (optional)'
                  | t: { assistant: assistant() })
            "
          ></textarea>
        </label>
        @if (chatGpt() && about(); as s) {
          <p class="about small">
            <mc-icon name="sessions" [size]="14" />
            <span>{{
              'About the session “{name}”: ChatGPT is told to ask it for what it needs to know.'
                | t: { name: s.name }
            }}</span>
            <button
              type="button"
              class="btn ghost icon-only small"
              [attr.aria-label]="'Not about this session' | t"
              (click)="aboutNone.set(true)"
            >
              <mc-icon name="x" [size]="14" />
            </button>
          </p>
        }

        <div class="attach">
          <label class="btn">
            <mc-icon name="image" [size]="16" /> {{ 'Add images' | t }}
            <input
              type="file"
              accept="image/*"
              multiple
              class="visually-hidden"
              (change)="onFiles($event)"
            />
          </label>
          <span class="muted small">{{ 'PNG, JPEG, GIF or WebP · up to 10 · 5 MB each' | t }}</span>
        </div>
        @if (images().length) {
          <div class="thumbs">
            @for (img of images(); track $index) {
              <figure class="thumb">
                <img [src]="img.preview" [alt]="img.name" />
                <button
                  type="button"
                  class="remove"
                  [attr.aria-label]="'Remove {name}' | t: { name: img.name }"
                  (click)="removeImage($index)"
                >
                  <mc-icon name="x" [size]="14" />
                </button>
              </figure>
            }
          </div>
        }
      </section>

      @if (error()) {
        <p class="notice error" role="alert">{{ error() }}</p>
      }

      <div class="actions">
        <button
          class="btn primary"
          type="button"
          [disabled]="starting() || !placed() || (chatGpt() && !chatGptCanStart())"
          (click)="start()"
        >
          <mc-icon name="send" [size]="16" />
          @if (starting()) {
            {{ 'Starting…' | t }}
          } @else if (target(); as t) {
            {{ 'Start on {name}' | t: { name: t.name } }}
          } @else {
            {{ 'Start session' | t }}
          }
        </button>
        @if (!placed()) {
          <span class="muted small">{{ 'Pick a project first.' | t }}</span>
        }
      </div>
    </div>
    <mc-chatgpt-app-sheet [open]="bringing()" (closed)="bringing.set(false)" />
  `,
  styles: [
    `
      section.card {
        margin-bottom: 0.75rem;
      }
      mc-chatgpt-card {
        display: block;
        margin-bottom: 0.75rem;
      }
      h2.first {
        margin-top: 0;
      }
      .filter {
        margin-bottom: 0.5rem;
      }
      .projects {
        display: grid;
        gap: 0.4rem;
        max-height: 22rem;
        overflow-y: auto;
      }
      .project {
        appearance: none;
        display: flex;
        align-items: center;
        gap: 0.65rem;
        width: 100%;
        min-height: var(--tap);
        padding: 0.5rem 0.7rem;
        text-align: left;
        font: inherit;
        color: var(--text);
        background: var(--panel-2);
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        cursor: pointer;
      }
      .project mc-icon {
        color: var(--faint);
      }
      .project.on {
        border-color: var(--accent);
        background: var(--accent-soft);
      }
      .project.on mc-icon {
        color: var(--accent-text);
      }
      .pmain {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
      }
      .pname {
        font-weight: 500;
      }
      .ppath {
        font-family: var(--mono);
        font-size: 0.75rem;
        color: var(--muted);
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .pwhen {
        font-size: 0.75rem;
        color: var(--faint);
        white-space: nowrap;
      }
      .path {
        margin-top: 0.75rem;
      }
      .wheres {
        display: flex;
        flex-wrap: wrap;
        gap: 0.4rem;
      }
      .where {
        appearance: none;
        display: inline-flex;
        align-items: center;
        gap: 0.45rem;
        min-height: var(--tap);
        padding: 0.4rem 0.75rem;
        font: inherit;
        color: var(--text);
        background: var(--panel-2);
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        cursor: pointer;
      }
      .where mc-icon {
        color: var(--faint);
      }
      .where.on {
        border-color: var(--accent);
        background: var(--accent-soft);
      }
      .where.on mc-icon {
        color: var(--accent-text);
      }
      .who {
        flex: 1 1 12rem;
        flex-direction: column;
        align-items: flex-start;
        gap: 0.1rem;
        text-align: left;
      }
      .wname {
        font-weight: 600;
      }
      .whint {
        font-size: 0.8rem;
        color: var(--muted);
      }
      .bring {
        margin-top: 0.6rem;
        max-width: 100%;
        height: auto;
        text-align: left;
        white-space: normal;
      }
      .where:disabled {
        cursor: default;
        opacity: 0.6;
      }
      .about {
        display: flex;
        align-items: center;
        gap: 0.45rem;
        margin: 0.5rem 0 0;
        color: var(--muted);
      }
      .about span {
        min-width: 0;
        overflow-wrap: anywhere;
      }
      .attach {
        display: flex;
        align-items: center;
        gap: 0.75rem;
        flex-wrap: wrap;
        margin-top: 0.75rem;
      }
      .thumbs {
        display: flex;
        gap: 0.5rem;
        flex-wrap: wrap;
        margin-top: 0.75rem;
      }
      .thumb {
        position: relative;
        margin: 0;
        width: 4.5rem;
        height: 4.5rem;
        border-radius: var(--radius-sm);
        overflow: hidden;
        border: 1px solid var(--border);
      }
      .thumb img {
        width: 100%;
        height: 100%;
        object-fit: cover;
        display: block;
      }
      .remove {
        position: absolute;
        top: 0.2rem;
        right: 0.2rem;
        width: 1.6rem;
        height: 1.6rem;
        border-radius: 50%;
        border: 0;
        background: var(--scrim);
        color: #fff;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        cursor: pointer;
      }
      /* A 44 px hit area from the thumbnail's corner (it clips overflow). */
      .remove::before {
        content: '';
        position: absolute;
        top: -0.2rem;
        right: -0.2rem;
        width: var(--tap);
        height: var(--tap);
      }
      .actions {
        display: flex;
        align-items: center;
        gap: 0.75rem;
        flex-wrap: wrap;
        margin: 1rem 0 2rem;
      }
      @media (max-width: 767px) {
        .actions .btn {
          width: 100%;
        }
      }
    `,
  ],
})
export class NewSessionComponent {
  private readonly params = inject(ActivatedRoute).snapshot.queryParamMap;
  private api = inject(ApiService);
  private auth = inject(AuthService);
  private router = inject(Router);
  private realtime = inject(RealtimeService);
  private machines = inject(MachinesService);
  private scopes = inject(MachineScopes);
  protected readonly accounts = inject(AccountsService);
  private readonly options = viewChild(LaunchOptionsComponent);
  private readonly chatGptOptions = viewChild(ChatGptOptionsComponent);
  private readonly ownChatGpt = inject(ChatGptService);
  private readonly chatGptPlaces = inject(ChatGptPlacesService);

  protected readonly isDesktop = this.auth.isDesktop;
  protected readonly computer = computerNoun;
  /** Other computers it can start on: the paired ones, while Machines is on. */
  protected readonly wheres = computed<Where[]>(() => {
    const v = this.machines.view();
    if (!v?.enabled) return [];
    return v.peers.map((p) => {
      const drive = grantedByPeer(p, 'control') !== false;
      const os: HostOs = p.os === 'macos' || p.os === 'windows' ? p.os : 'linux';
      return {
        id: p.id,
        name: p.name,
        label: !p.online
          ? tr('{name} (offline)', { name: p.name })
          : drive
            ? p.name
            : tr('{name} (watch only)', { name: p.name }),
        os,
        ready: p.online && drive,
      };
    });
  });
  /** The computer picked ('' = this one). */
  protected readonly where = signal(this.params.get('machine') ?? '');
  /** The other computer it starts on, when one is picked and can. */
  protected readonly target = computed(
    () => this.wheres().find((w) => w.id === this.where() && w.ready) ?? null,
  );
  /** The settings and models of the computer it starts on. */
  protected readonly defaultsService = computed(() => {
    const at = this.target();
    return at ? this.scopes.get(at.id, DefaultsService) : null;
  });
  /** ChatGPT where the session starts (docs/CHATGPT.md). */
  protected readonly chatGptService = computed(() => {
    const at = this.target();
    return at ? this.scopes.get(at.id, ChatGptService) : this.ownChatGpt;
  });
  /** ChatGPT is on that computer, so there is a choice. */
  protected readonly chatGptThere = computed(() => this.chatGptService().here());
  /** One of the user's computers has it. */
  protected readonly chatGptAnywhere = computed(
    () => this.chatGptThere() || this.ownChatGpt.here() || !!this.chatGptPlaces.elsewhere().length,
  );
  protected readonly chatGptReady = computed(() => this.chatGptService().ready());
  /** Its plan is used up: until when, and who answers meanwhile. */
  protected readonly chatGptUsedUp = computed(() => {
    const v = this.chatGpt() && this.chatGptReady() ? this.chatGptService().view() : null;
    return v ? usedUpNotice(v, goesToClaude(v), !this.free()) : '';
  });
  /** Who was chosen (`?assistant=chatgpt` chooses ChatGPT). */
  private readonly picked = signal(this.params.get('assistant') ?? 'claude');
  /** It is a ChatGPT conversation that starts: also while it cannot, which
   * the page says instead of starting Claude in its place. */
  protected readonly chatGpt = computed(() => this.picked() === 'chatgpt');
  /** Whether ChatGPT is there is still being asked. */
  protected readonly chatGptAsking = computed(() => {
    const state = this.chatGptService().view()?.state;
    return !state || state === 'checking';
  });
  /** It was chosen at least once: its options stay from then on. */
  protected readonly chatGptSeen = linkedSignal<boolean, boolean>({
    source: this.chatGpt,
    computation: (now, before) => now || !!before?.value,
  });
  /** A ChatGPT conversation begins with a message. */
  protected readonly chatGptCanStart = computed(
    () => this.chatGptReady() && (!!this.prompt().trim() || this.images().length > 0),
  );
  protected readonly assistant = computed(() => (this.chatGpt() ? 'ChatGPT' : 'Claude'));
  /** Where a conversation about no project works, on that computer. */
  protected readonly freeFolder = computed(() =>
    this.chatGpt() && this.chatGptReady() ? (this.chatGptService().view()?.folder ?? '') : '',
  );
  /** It is about none. */
  protected readonly free = computed(() => !!this.freeFolder() && !this.cwd().trim());
  /** Where it works is known. */
  protected readonly placed = computed(() => this.free() || !!this.cwd().trim());
  /** The person said where; until then ChatGPT says it ({@link sentThere}). */
  private whereSaid = !!this.where();
  /** The other computer was picked because ChatGPT is there. */
  protected readonly sentThere = signal(false);
  /** The sheet of the ChatGPT app's conversations is open. */
  protected readonly bringing = signal(false);
  /** An example folder in the desktop's own form (the other computer's). */
  protected readonly cwdPlaceholder = computed(() =>
    folderExample(this.target()?.os ?? this.auth.hostOs(), 'project'),
  );
  protected readonly projects = signal<ProjectInfo[]>([]);
  protected readonly loadingProjects = signal(true);
  protected readonly projectQuery = signal('');
  protected readonly cwd = signal('');
  /** The person said which project (or that there is none). */
  private projectSaid = false;
  /** Words written on the ChatGPT page come along. */
  protected readonly prompt = signal(wordsBrought());
  /** The person took the session it is about out again. */
  protected readonly aboutNone = signal(false);
  /** … as its computer has it: the list knows only sessions that run or did
   * lately. */
  private readonly aboutRead = signal<SessionSummary | null>(null);
  /** The session it is about: its id, name and folder, and its computer. */
  protected readonly about = computed(() => {
    const id = this.params.get('about') ?? '';
    const machine = this.params.get('on') ?? '';
    if (!id || this.aboutNone()) return null;
    const realtime = machine ? this.scopes.get(machine, RealtimeService) : this.realtime;
    const s = realtime.session(id)() ?? this.aboutRead();
    if (!s) return null;
    const v = this.machines.view();
    const peer = v?.peers.find((p) => p.id === machine);
    // By its own name: what it is called here, no other computer knows.
    const computer = machine ? (peer?.ownName ?? peer?.name ?? '') : (v?.self.name ?? '');
    return { id, machine, computer, name: sessionName(s), cwd: s.cwd };
  });
  protected readonly images = signal<Attachment[]>([]);
  protected readonly starting = signal(false);
  protected readonly error = signal('');

  protected readonly shownProjects = computed(() => {
    const q = this.projectQuery().trim().toLowerCase();
    const list = this.projects();
    return q
      ? list.filter((p) => p.name.toLowerCase().includes(q) || p.path.toLowerCase().includes(q))
      : list;
  });

  protected readonly short = shortPath;

  /** Who the session runs under unless picked here: the project's
   * account, else the default for new sessions (as the server decides). */
  private readonly autoAccount = computed(() => this.accounts.accountFor(this.cwd()));
  private readonly autoAccountId = computed(() => this.autoAccount().id);
  /** The account picked; follows the project until one is chosen here (and
   * again once another project brings another account). */
  protected readonly account = linkedSignal(() => this.autoAccountId());
  protected readonly accountHint = computed(() => {
    const auto = this.autoAccount();
    const a = this.accounts.byId(this.account());
    const why =
      this.account() !== auto.id
        ? tr('Chosen here, for this session.')
        : auto.via === 'project'
          ? tr('The account of {folder}, set on the Accounts page.', {
              folder: shortPath(auto.dir),
            })
          : tr('The default for new sessions.');
    if (!a) return why;
    const computer = computerNoun();
    const what =
      a.kind === 'token'
        ? tr("It shares this {computer}'s projects and conversations.", { computer })
        : a.isDefault
          ? tr("It uses this {computer}'s own Claude Code setup.", { computer })
          : a.dir
            ? tr('It uses its own Claude Code setup in {dir}.', { dir: shortPath(a.dir) })
            : tr('It uses its own Claude Code setup.');
    return `${why} ${what}`;
  });
  protected readonly accountWarning = computed(() => {
    const a = this.accounts.byId(this.account());
    if (!a) return '';
    const reason = cannotRunReason(a);
    if (reason) return `${a.name}: ${reason}. ${this.fixWhere()}`;
    if (a.attention === 'authFailed') {
      return tr('A session of {name} could not sign in lately: it may need signing in again.', {
        name: a.name,
      });
    }
    return '';
  });

  constructor() {
    let shownFor = this.target()?.id ?? '';
    void this.loadProjects(shownFor);
    // Another computer picked (or this one again): its projects.
    effect(() => {
      const id = this.target()?.id ?? '';
      if (id === shownFor) return;
      shownFor = id;
      untracked(() => {
        this.projectSaid = false;
        this.cwd.set('');
        this.projectQuery.set('');
        this.projects.set([]);
        this.error.set('');
        void this.loadProjects(id);
      });
    });
    // A picker needs the accounts: with only the Default nothing sent them.
    void this.accounts.ensureLoaded();
    // A conversation with ChatGPT starts where it is, unless the person said
    // where; one with Claude here again.
    this.chatGptPlaces.follow();
    effect(() => {
      const to = this.chatGpt() ? this.chatGptPlaces.best()?.machine : '';
      untracked(() => {
        if (this.whereSaid || to === undefined || to === this.where()) return;
        this.where.set(to);
        this.sentThere.set(!!to);
      });
    });
    // Until the person says where it works: in the project of the session it
    // is about, on that computer; else in the only one there is — but
    // ChatGPT in none, where it has a folder for that.
    effect(() => {
      const s = this.chatGpt() ? this.about() : null;
      const same = !!s && (this.target()?.id ?? '') === s.machine;
      const [only, more] = this.projects();
      const path = only && !more && !this.freeFolder() ? only.path : '';
      untracked(() => {
        if (!this.projectSaid) this.cwd.set(same ? s.cwd : path);
      });
    });
    // Whether ChatGPT is there, on whichever computer it starts: another
    // one's is read again each time it is picked, and when that computer
    // says something else of it.
    let said = '';
    effect(() => {
      const chatGpt = this.chatGptService();
      const at = this.target()?.id ?? '';
      const c = at ? this.chatGptPlaces.said(at) : undefined;
      const now = `${at} ${c?.state} ${c?.usedUp}`;
      if (at && now === said) return;
      said = now;
      untracked(() => (at ? chatGpt.look() : chatGpt.ensureLoaded()));
    });
    void this.readAbout();
  }

  /** The session it is about, read from its computer. */
  private async readAbout(): Promise<void> {
    const id = this.params.get('about');
    if (!id) return;
    const machine = this.params.get('on') ?? '';
    const api = machine ? this.scopes.api(machine) : this.api;
    // (One that is gone, or a computer that is off: it is about nothing.)
    const s = await api.getSession(id).catch(() => null);
    this.aboutRead.set(s);
  }

  protected pickAssistant(who: 'claude' | 'chatgpt'): void {
    this.picked.set(who);
    this.error.set('');
  }

  /** The person says where it works — and so on which computer: ChatGPT
   * moves it no more. */
  protected pickProject(path: string): void {
    this.projectSaid = true;
    if (this.chatGpt()) this.whereSaid = true;
    this.cwd.set(path);
  }

  protected pickWhere(id: string): void {
    this.whereSaid = true;
    this.sentThere.set(false);
    this.where.set(id);
  }

  protected canRun(a: AccountView): boolean {
    return accountCanRun(a);
  }

  protected accountOption(a: AccountView): string {
    const reason = cannotRunReason(a);
    const who = a.email ? ` — ${a.email}` : '';
    return reason ? `${a.name} (${reason})` : `${a.name}${who}`;
  }

  private fixWhere(): string {
    return this.isDesktop()
      ? tr('Fix it on the Accounts page.')
      : tr('Fix it on the Accounts page of the desktop app.');
  }

  protected async onFiles(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    input.value = '';
    this.error.set('');
    for (const file of files) {
      if (this.images().length >= MAX_IMAGES) {
        this.error.set(tr('At most {n} images.', { n: MAX_IMAGES }));
        break;
      }
      try {
        // Same as the composer: phone photos are downscaled (≤ 2048 px) and
        // re-encoded as needed, instead of refused or sent full size.
        const img = await prepareImage(file);
        this.images.update((prev) => [
          ...prev,
          {
            name: file.name,
            mediaType: img.mediaType,
            data: img.data,
            preview: `data:${img.mediaType};base64,${img.data}`,
          },
        ]);
      } catch (e) {
        this.error.set(`${file.name}: ${errorMessage(e)}`);
      }
    }
  }

  protected removeImage(i: number): void {
    this.images.update((prev) => prev.filter((_, j) => j !== i));
  }

  protected async start(): Promise<void> {
    const cwd = this.cwd().trim();
    if (!this.placed() || this.starting()) return;
    const chatGpt = this.chatGpt();
    const opts = this.options();
    this.starting.set(true);
    this.error.set('');
    // Another computer: through its scope, under its own account.
    const machine = this.target()?.id ?? '';
    const api = machine ? this.scopes.api(machine) : this.api;
    // Only while several accounts exist: the request is unchanged otherwise.
    const account = this.accounts.multi() && !machine && !chatGpt ? this.account() : '';
    try {
      const prompt = this.message();
      const images = this.images().map(({ mediaType, data }) => ({ mediaType, data }));
      const res = await api.spawnSession({
        cwd,
        ...(prompt ? { prompt } : {}),
        ...(chatGpt
          ? { assistant: 'chatgpt' as const, ...this.chatGptOptions()?.value() }
          : opts?.value()),
        ...(images.length ? { images } : {}),
        ...(account ? { account } : {}),
      });
      if (res?.id) void this.router.navigate(sessionLink(res.id, machine));
      else void this.router.navigate(['/']);
    } catch (e) {
      const code = e instanceof ApiError ? (e.code ?? '') : '';
      const accountRefused = [
        'account_token_missing',
        'unknown_account',
        'account_needs_copy',
      ].includes(code);
      if (code === 'unknown_account') void this.accounts.refresh();
      this.error.set(
        tr('Could not start the session: {error}', {
          error: accountRefused
            ? accountErrorText(e, this.accounts.byId(account)?.name)
            : errorMessage(e),
        }),
      );
    } finally {
      this.starting.set(false);
    }
  }

  /** The first message: with ChatGPT about a session, saying which one to
   * ask. */
  private message(): string {
    const words = this.prompt().trim();
    const s = this.chatGpt() ? this.about() : null;
    if (!s) return words;
    const which = s.computer
      ? tr('This is about the Claude session “{name}” (id {id}) on the computer {computer}.', s)
      : tr('This is about the Claude session “{name}” (id {id}).', s);
    const ask = tr('Ask it with session_ask for what you need to know about its project.');
    return `${which} ${ask}\n\n${words}`;
  }

  /** The projects of this computer (`machine` ''), or another's. */
  private async loadProjects(machine: string): Promise<void> {
    const current = () => (this.target()?.id ?? '') === machine;
    this.loadingProjects.set(true);
    try {
      const api = machine ? this.scopes.api(machine) : this.api;
      const { projects } = await api.getProjects();
      if (!current()) return;
      const sorted = [...(projects ?? [])].sort(
        (a, b) => (b.lastActivityAt ?? 0) - (a.lastActivityAt ?? 0),
      );
      this.projects.set(sorted);
    } catch (e) {
      if (current()) {
        this.error.set(tr('Could not load projects: {error}', { error: errorMessage(e) }));
      }
    } finally {
      if (current()) this.loadingProjects.set(false);
    }
  }
}
