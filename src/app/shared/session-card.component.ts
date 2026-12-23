import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { isChatGpt } from '../core/chatgpt';
import { computerNoun, tr } from '../core/i18n/i18n';
import { TPipe } from '../core/i18n/t.pipe';
import { ListDetailService } from '../core/list-detail';
import { MachinesService } from '../core/machines.service';
import { PendingRef, SessionSummary } from '../core/models';
import { NowService } from '../core/now.service';
import type { MachineTag } from '../core/remote-sessions.service';
import { pinKey } from '../core/pins';
import { restartText } from '../core/restarts';
import { RestartsService } from '../core/restarts.service';
import { scheduledChip } from '../core/schedules';
import { PinsService } from '../core/pins.service';
import { sessionLink } from '../core/session-links';
import { sessionPaused } from '../core/usage-guard';
import { ViewportService } from '../core/viewport.service';
import { AccountChipComponent } from './account-chip.component';
import { ActivityLineComponent } from './activity-line.component';
import { ChannelBadgeComponent } from './channel-badge.component';
import { ChipComponent } from './chip.component';
import { ContextMeterComponent } from './context-meter.component';
import { CostComponent } from './cost.component';
import { IconComponent, IconName } from './icon.component';
import { PendingCardComponent } from './pending-card.component';
import { effortText, fastText, thinkingChip, ultracodeText } from './session-settings';
import { StatusPillComponent } from './status-pill.component';
import { TimeAgoComponent } from './time-ago.component';
import { pausedDetail, pausedLabel } from './usage-paused';
import {
  Tone,
  accessLabel,
  effortShortLabel,
  modeLabel,
  pastClock,
  sessionName,
  shortPath,
} from './util';

/** One part of the packed settings chip (the smallest screens). */
interface PackedPart {
  kind: 'effort' | 'ultracode' | 'fast';
  text: string;
  /** Said before `text` to screen readers only. */
  sr: string;
}

/**
 * One session in a list: status, live activity line, chips (surface/channel,
 * the Claude account while there are several, model, effort, ultracode,
 * thinking, fast, mode, agents, todos, context, cost, branch, PR) and —
 * when there is exactly one pending request — a
 * compact card with quick actions for the simple cases (else "Review").
 * Only the title is a link, so the buttons inside stay valid, separately
 * focusable controls. The setting chips stay short (how a value is known is
 * in their tooltip and screen-reader text), and appear only when there is
 * something to say: ultracode when on (not when off, unknown or unavailable:
 * the session page says which), thinking when off or used. On the smallest
 * screens effort, ultracode and fast share one chip and thinking shows only
 * its figure, so the settings add at most one row of chips. While the list
 * selects (Sessions › Select) a checkbox leads the top row.
 *
 * On a wide screen the card of the session open beside the list is marked
 * (`current`, docs/UI-REDESIGN.md §9), and its name is the link the list's
 * keys move to (`data-nav-open`).
 *
 * Another computer's session (`machine`) leads its chips with that
 * computer's name and opens its page there; while that computer is offline
 * the card is greyed, says since when, and offers no quick answers
 * (docs/PLAN-MACHINES.md §6.1). A session that moved to another computer
 * (`livesOn`) is shaded, with a chip saying where it lives now (§5.7).
 *
 * A ChatGPT conversation (docs/CHATGPT.md) says so where another names the
 * app it runs in, and what it may do when that is not its folder only.
 *
 * A session with scheduled prompts (Help › Schedule a prompt) has a chip
 * saying when the next one sends ("Prompt in 2 h"), that one waits, or
 * that they are paused.
 *
 * A paused session — near a plan limit (Settings › Usage limits) or by
 * hand (*Pause…*), here or on another computer — has an amber edge and
 * leads its chips with *Paused until …* or *Paused* (⏸ when its work was
 * stopped, 🕑 when its scheduled run waits, ⌛ while it waits for a safe
 * moment to pause), whose tooltip says why and when it goes on.
 *
 * The pin at the end of the top row keeps the session at the top of
 * Sessions (its *Pinned* group, `PinsService`); with a mouse it shows on
 * hover, always once pinned.
 *
 * A session a restart stopped (the computer's or Mother Claude's,
 * `core/restarts.ts`) says so in a line below its folder, with *Continue*
 * (as it ran: its model, effort and mode) and *Dismiss* (it leaves the
 * list's *Stopped by a restart*).
 */
@Component({
  selector: 'mc-session-card',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [
    RouterLink,
    AccountChipComponent,
    ActivityLineComponent,
    ChannelBadgeComponent,
    ChipComponent,
    ContextMeterComponent,
    CostComponent,
    IconComponent,
    PendingCardComponent,
    StatusPillComponent,
    TimeAgoComponent,
    TPipe,
  ],
  host: {
    '[attr.data-status]': 'session().status',
    '[attr.data-selected]': "selectable() && selected() ? '' : null",
    '[class.offline]': 'offline()',
    '[class.away]': '!!livesText()',
    '[class.paused]': '!!paused()',
    '[class.restarted]': '!!restart()',
    '[class.current]': 'current()',
    '[attr.data-nav-current]': "current() ? '' : null",
  },
  template: `
    @let s = session();
    <div class="top">
      @if (selectable()) {
        <label class="pick">
          <input
            type="checkbox"
            [checked]="selected()"
            [attr.aria-label]="'Select {name}' | t: { name: name() }"
            (change)="toggled.emit()"
          />
        </label>
      }
      <mc-status-pill [status]="s.status" [live]="s.live" [activity]="s.activity" />
      <a
        class="name"
        data-nav-open
        [routerLink]="link()"
        [attr.aria-current]="current() ? 'page' : null"
        >{{ name() }}</a
      >
      <mc-time class="when" [ms]="s.lastActivityAt" />
      <button
        type="button"
        class="pin"
        [class.on]="pinned()"
        [attr.aria-pressed]="pinned()"
        [attr.aria-label]="
          (pinned() ? 'Unpin {name}' : 'Pin {name} to the top') | t: { name: name() }
        "
        [title]="(pinned() ? 'Unpin' : 'Pin to the top') | t"
        [disabled]="pinBusy()"
        (click)="togglePin()"
      >
        <mc-icon name="pin" [size]="15" />
      </button>
    </div>

    @if (offline()) {
      <p class="last offline-line">{{ offlineText() }}</p>
    } @else if (showActivity()) {
      <mc-activity-line [activity]="s.activity" />
    } @else if (s.lastMessage || s.lastPrompt) {
      <p class="last">{{ s.lastMessage || s.lastPrompt }}</p>
    }

    <div class="chips">
      @if (paused(); as x) {
        <mc-chip
          class="pchip"
          [icon]="x.state === 'held' ? 'clock' : x.state === 'pausing' ? 'hourglass' : 'pause'"
          tone="amber"
          [attr.title]="pausedTitle()"
          ><span class="visually-hidden">{{ pausedTitle() }} </span
          ><span class="ptext" aria-hidden="true">{{ pausedText() }}</span></mc-chip
        >
      }
      @if (machine(); as m) {
        <mc-chip class="mchip" icon="monitor" [attr.title]="m.name">{{ m.name }}</mc-chip>
      }
      @if (livesText(); as l) {
        <mc-chip class="lchip" icon="monitor" tone="amber" [attr.title]="l">{{ l }}</mc-chip>
      }
      @if (scheduled(); as c) {
        <mc-chip
          class="schip"
          [icon]="c.tone === 'muted' ? 'pause' : 'clock'"
          [tone]="c.tone"
          [attr.title]="c.title"
          ><span class="visually-hidden">{{ c.title }} </span
          ><span class="stext" aria-hidden="true">{{ c.text }}</span></mc-chip
        >
      }
      <mc-channel-badge [surface]="s.surface" [control]="s.control" [session]="s" />
      @if (s.account; as a) {
        <mc-account-chip [account]="a" />
      }
      @if (s.model) {
        <mc-chip>{{ s.model.label }}</mc-chip>
      }
      @if (viewport.narrow()) {
        <!-- The smallest screens: effort, ultracode and fast share a chip and
             thinking shows only its figure, so they add at most one row. -->
        @if (packed(); as p) {
          <mc-chip class="packed" [icon]="p.icon" [tone]="p.tone" [attr.title]="p.title">
            @for (part of p.parts; track part.kind; let first = $first) {
              @if (!first) {
                <span class="sep" aria-hidden="true"> · </span>
              }
              <span [class]="part.kind"
                ><span class="visually-hidden">{{ part.sr }}</span
                >{{ part.text }}</span
              >
            }
          </mc-chip>
        }
        @if (thinking(); as t) {
          <mc-chip icon="lightbulb" [attr.title]="t.title"
            ><span class="visually-hidden">{{ 'Thinking' | t }} </span>{{ t.short }}</mc-chip
          >
        }
      } @else {
        @if (s.effort) {
          <mc-chip icon="gauge" [attr.title]="'Effort: {value}' | t: { value: effort() }"
            ><span class="visually-hidden">{{ 'Effort' | t }} </span>{{ effortShort() }}</mc-chip
          >
        }
        @if (s.ultracode === 'on') {
          <mc-chip
            icon="workflow"
            tone="accent"
            [attr.title]="'Ultracode: {value}' | t: { value: ultracode() }"
            >Ultracode</mc-chip
          >
        }
        @if (thinking(); as t) {
          <mc-chip icon="lightbulb" [attr.title]="t.title">{{ t.text }}</mc-chip>
        }
        @if (s.fast) {
          <mc-chip icon="zap" tone="blue" [attr.title]="fast()">{{ 'Fast' | t }}</mc-chip>
        }
      }
      @if (chatGpt()) {
        @if (s.access && s.access !== 'folder') {
          <mc-chip [tone]="s.access === 'full' ? 'red' : 'muted'">{{ access(s.access) }}</mc-chip>
        }
      } @else if (s.permissionMode && s.permissionMode !== 'default') {
        <mc-chip [tone]="s.permissionMode === 'bypassPermissions' ? 'red' : 'muted'">{{
          mode()
        }}</mc-chip>
      }
      @if (s.agents.running) {
        <mc-chip icon="agents" tone="green">{{
          '{n} running' | t: { n: s.agents.running }
        }}</mc-chip>
      }
      @if (s.todos; as t) {
        @if (t.total) {
          <mc-chip icon="check" [tone]="t.done === t.total ? 'green' : 'muted'"
            >{{ t.done }}/{{ t.total }}</mc-chip
          >
        }
      }
      @if (s.context) {
        <mc-context-meter [context]="s.context" />
      }
      @if (s.costUsd !== undefined && s.costUsd !== null) {
        <mc-chip><mc-cost [usd]="s.costUsd" [final]="!!s.costFinal" /></mc-chip>
      }
      @if (s.gitBranch) {
        <mc-chip icon="branch">{{ s.gitBranch }}</mc-chip>
      }
      @if (s.prLink) {
        <mc-chip tone="blue">PR #{{ s.prLink.number }}</mc-chip>
      }
      @if (s.queued) {
        <mc-chip tone="blue">{{ '{n} queued' | t: { n: s.queued } }}</mc-chip>
      }
      @if (s.lastError) {
        <mc-chip tone="red" icon="alert">{{ s.lastError.kind }}</mc-chip>
      }
    </div>

    <div class="where">
      <mc-icon name="folder" [size]="13" />
      <span class="ellipsis">{{ s.projectName }} · {{ path() }}</span>
    </div>

    @if (restart(); as r) {
      <div class="restart">
        <mc-icon name="refresh" [size]="14" />
        <span class="rtext">{{ r.text }}</span>
        @if (!offline()) {
          <span class="ractions">
            @if (r.canContinue) {
              <button
                type="button"
                class="btn small primary"
                [disabled]="continuing()"
                (click)="continueIt()"
              >
                <mc-icon name="play" [size]="13" />
                {{ continuing() ? ('Continuing…' | t) : ('Continue' | t) }}
              </button>
            }
            <button
              type="button"
              class="btn small ghost"
              [disabled]="dismissing()"
              [attr.aria-label]="'Dismiss {name} from this list' | t: { name: name() }"
              (click)="dismissIt()"
            >
              {{ 'Dismiss||stopped session' | t }}
            </button>
          </span>
        }
      </div>
    }

    <!-- An offline computer's requests wait until it is back. -->
    @if (!offline() && single(); as p) {
      <mc-pending-card
        [item]="p"
        [session]="s"
        [compact]="true"
        [machine]="machine()?.id ?? null"
      />
    } @else if (!offline() && s.pending.length > 1) {
      <a class="more-pending" [routerLink]="link()">
        <mc-icon name="inbox" [size]="15" />
        {{ '{n} requests waiting · Review' | t: { n: s.pending.length } }}
        <mc-icon name="chevronRight" [size]="15" />
      </a>
    }
  `,
  styles: [
    `
      :host {
        position: relative;
        display: flex;
        flex-direction: column;
        gap: 0.45rem;
        min-width: 0;
        background: var(--panel);
        border: 1px solid var(--border);
        border-radius: var(--radius);
        padding: 0.75rem 0.9rem;
        transition: border-color 0.12s ease;
      }
      :host(:hover) {
        border-color: var(--border-strong);
      }
      :host(:focus-within) {
        border-color: var(--accent);
      }
      :host([data-status='waiting']) {
        border-color: var(--amber-border);
      }
      :host([data-selected]) {
        border-color: var(--accent);
        background: color-mix(in srgb, var(--accent-soft) 45%, var(--panel));
      }
      /* Stopped by a restart (a pause or being open beside the list says
         more, below). */
      :host(.restarted) {
        box-shadow: inset 3px 0 0 var(--amber-border);
      }
      /* Held by the usage guard until its account's limit resets. */
      :host(.paused) {
        border-color: var(--amber-border);
        box-shadow: inset 3px 0 0 var(--amber);
      }
      .pchip {
        max-width: 14rem;
      }
      /* Open beside the list. */
      :host(.current) {
        border-color: var(--accent);
        box-shadow: inset 3px 0 0 var(--accent);
        background: color-mix(in srgb, var(--accent-soft) 30%, var(--panel));
      }
      /* Another computer, offline: what shows is from when it was heard. */
      :host(.offline) {
        border-style: dashed;
        background: var(--panel-2);
      }
      :host(.offline) > * {
        opacity: 0.6;
        filter: grayscale(1);
      }
      .mchip,
      .lchip {
        max-width: 12rem;
      }
      /* Lives on another computer now: this copy is read only. */
      :host(.away) {
        background: var(--panel-2);
      }
      :host(.away) .name,
      :host(.away) .last {
        color: var(--muted);
      }
      /* A tap target of the full size, without growing the row. */
      .pick {
        flex: 0 0 auto;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        min-width: var(--tap);
        min-height: var(--tap);
        margin: -0.75rem -0.55rem -0.75rem -0.85rem;
        cursor: pointer;
      }
      .pick input {
        width: 1.05rem;
        height: 1.05rem;
      }
      .top {
        display: flex;
        align-items: center;
        gap: 0.55rem;
        min-width: 0;
      }
      .name {
        flex: 1;
        min-width: 0;
        font-weight: 600;
        color: var(--text);
        text-decoration: none;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .name:hover {
        color: var(--accent-text);
      }
      .when {
        font-size: 0.75rem;
        color: var(--faint);
        white-space: nowrap;
      }
      /* Pin to the top: a tap target of the full size, without growing the
         row; with a mouse it shows on hover (always once pinned). */
      .pin {
        appearance: none;
        flex: 0 0 auto;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        min-width: var(--tap);
        min-height: var(--tap);
        margin: -0.75rem -0.75rem -0.75rem -0.45rem;
        padding: 0;
        border: 0;
        background: none;
        color: var(--faint);
        cursor: pointer;
      }
      .pin:hover {
        color: var(--text);
      }
      .pin.on {
        color: var(--accent-text);
      }
      @media (hover: hover) {
        .pin:not(.on) {
          opacity: 0;
        }
        :host(:hover) .pin,
        .pin:focus-visible {
          opacity: 1;
        }
      }
      .last {
        margin: 0;
        font-size: 0.85rem;
        color: var(--muted);
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .chips {
        display: flex;
        flex-wrap: wrap;
        gap: 0.3rem;
        align-items: center;
      }
      .packed .ultracode {
        color: var(--accent-text);
      }
      .packed .fast {
        color: var(--blue);
      }
      .where {
        display: flex;
        align-items: center;
        gap: 0.35rem;
        font-size: 0.75rem;
        color: var(--faint);
        min-width: 0;
      }
      /* Stopped by a restart: what stopped it, Continue, Dismiss. */
      .restart {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.4rem 0.5rem;
        padding: 0.4rem 0.55rem;
        border-radius: var(--radius-sm);
        background: var(--amber-soft);
        color: var(--amber);
        font-size: 0.8rem;
      }
      .rtext {
        flex: 1 1 12rem;
        min-width: 0;
      }
      .ractions {
        display: inline-flex;
        gap: 0.35rem;
      }
      .more-pending {
        display: inline-flex;
        align-items: center;
        gap: 0.35rem;
        align-self: flex-start;
        min-height: 36px;
        font-size: 0.85rem;
        font-weight: 500;
        color: var(--amber);
        text-decoration: none;
      }
    `,
  ],
})
export class SessionCardComponent {
  private clock = inject(NowService);
  private machines = inject(MachinesService);
  private listDetail = inject(ListDetailService);
  private pins = inject(PinsService);
  private restarts = inject(RestartsService);
  protected readonly viewport = inject(ViewportService);
  readonly session = input.required<SessionSummary>();
  /** Show a checkbox (Sessions › Select). */
  readonly selectable = input(false);
  readonly selected = input(false);
  /** The other computer it runs on (null: this one). */
  readonly machine = input<MachineTag | null>(null);
  /** The checkbox was ticked or cleared. */
  readonly toggled = output<void>();

  protected readonly name = computed(() => sessionName(this.session()));
  /** The computer it runs on (null: this one), as its pin names it. */
  private readonly onMachine = computed(() => this.machine()?.id ?? this.session().machine ?? null);
  /** Pinned to the top of Sessions. */
  protected readonly pinned = computed(() =>
    this.pins.isPinned(this.session().id, this.onMachine()),
  );
  protected readonly pinBusy = computed(() =>
    this.pins.busy().has(pinKey(this.session().id, this.onMachine())),
  );
  /** How a pause holds it (its summary says, wherever it runs). */
  protected readonly paused = computed(() => {
    const s = this.session();
    const x = sessionPaused(s);
    // A scheduled run waits only while its process runs.
    return x?.state === 'held' && !s.live ? null : x;
  });
  protected readonly pausedText = computed(() => {
    const x = this.paused();
    return x ? pausedLabel(x, this.clock.now()) : '';
  });
  protected readonly pausedTitle = computed(() => {
    const x = this.paused();
    return x ? pausedDetail(x, this.clock.now()) : '';
  });
  /** It lives on another computer now (its lease names one): where. */
  protected readonly livesText = computed(() => {
    const l = this.session().livesOn;
    if (!l) return '';
    if (l.machine === this.machines.view()?.self.id) {
      return tr('Lives on this {computer}', { computer: computerNoun() });
    }
    return tr('Lives on {name}', { name: this.machines.peer(l.machine)?.name || l.name });
  });
  /** Its scheduled prompts (Help › Schedule a prompt): when the next one
   * sends, or that one waits or all are paused. */
  protected readonly scheduled = computed(() => {
    const sc = this.session().scheduled;
    return sc ? scheduledChip(sc, this.clock.now()) : null;
  });
  protected readonly link = computed(() =>
    sessionLink(this.session().id, this.machine()?.id ?? this.session().machine),
  );
  /** It is the session open beside the list (wide screens). */
  protected readonly current = computed(() =>
    this.listDetail.isOpen(this.session().id, this.machine()?.id ?? this.session().machine),
  );
  /** Its computer is offline: the card shows the last state heard. */
  protected readonly offline = computed(() => this.machine()?.online === false);
  protected readonly offlineText = computed(() => {
    const m = this.machine();
    if (!m) return '';
    return m.since
      ? tr('{name} is offline since {time}', { name: m.name, time: pastClock(m.since) })
      : tr('{name} is offline', { name: m.name });
  });
  protected readonly effort = computed(() => effortText(this.session()));
  protected readonly effortShort = computed(() => effortShortLabel(this.session().effort));
  protected readonly ultracode = computed(() => {
    const s = this.session();
    if (s.ultracode !== 'on') return '';
    // Only a transcript marker's age ("5m ago") needs the ticking clock.
    return ultracodeText(s, s.ultracodeAt ? this.clock.now() : Date.now());
  });
  protected readonly thinking = computed(() => thinkingChip(this.session()));
  protected readonly fast = computed(() =>
    tr('Fast mode: {how}', { how: fastText(this.session()) }),
  );
  /** Effort, ultracode and fast mode as one chip ("Max · Ultracode · Fast"),
   * its title saying how each is known; null when none applies. */
  protected readonly packed = computed(() => {
    const s = this.session();
    const parts: PackedPart[] = [];
    const titles: string[] = [];
    if (s.effort) {
      parts.push({ kind: 'effort', text: this.effortShort(), sr: `${tr('Effort')} ` });
      titles.push(tr('Effort: {value}', { value: this.effort() }));
    }
    if (s.ultracode === 'on') {
      parts.push({ kind: 'ultracode', text: 'Ultracode', sr: '' });
      titles.push(tr('Ultracode: {value}', { value: this.ultracode() }));
    }
    if (s.fast) {
      parts.push({ kind: 'fast', text: tr('Fast'), sr: '' });
      titles.push(this.fast());
    }
    if (!parts.length) return null;
    const icon: IconName = s.effort ? 'gauge' : s.ultracode === 'on' ? 'workflow' : 'zap';
    const only = parts.length === 1 ? parts[0].kind : '';
    const tone: Tone = only === 'ultracode' ? 'accent' : only === 'fast' ? 'blue' : 'muted';
    return { parts, icon, tone, title: titles.join(' · ') };
  });
  protected readonly single = computed<PendingRef | null>(() => {
    const s = this.session();
    return s.pending?.length === 1 ? { ...s.pending[0], sessionId: s.id } : null;
  });
  protected readonly path = computed(() => shortPath(this.session().cwd));

  protected togglePin(): void {
    void this.pins.toggle(this.session().id, this.onMachine(), this.name());
  }

  /** Stopped by a restart: what stopped it, and whether it can go on from
   * here (one that lives on another computer now goes on there). */
  protected readonly restart = computed(() => {
    const s = this.session();
    if (!s.restart || s.live) return null;
    return {
      text: restartText(s.restart, this.machine()?.name ?? null),
      canContinue: !!s.control?.continueOwned && !s.livesOn,
    };
  });
  protected readonly continuing = signal(false);
  protected readonly dismissing = computed(() =>
    this.restarts.busy().has(pinKey(this.session().id, this.onMachine())),
  );

  protected async continueIt(): Promise<void> {
    if (this.continuing()) return;
    this.continuing.set(true);
    try {
      await this.restarts.continueSession(this.session(), this.onMachine());
    } finally {
      this.continuing.set(false);
    }
  }

  protected dismissIt(): void {
    void this.restarts.dismiss(this.session(), this.onMachine());
  }
  protected readonly mode = computed(() => modeLabel(this.session().permissionMode));
  protected readonly chatGpt = computed(() => isChatGpt(this.session()));
  protected readonly access = accessLabel;
  protected readonly showActivity = computed(() => {
    const s = this.session();
    return s.live || s.status === 'working' || s.status === 'waiting';
  });
}
