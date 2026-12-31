import { Injectable, NgZone, computed, effect, inject, signal, untracked } from '@angular/core';
import { Router } from '@angular/router';
import { Subscription } from 'rxjs';

import { ApiError, ApiService, describeError } from '../../core/api.service';
import { AuthService } from '../../core/auth.service';
import { assistantName, isChatGpt } from '../../core/chatgpt';
import { tr } from '../../core/i18n/i18n';
import { LiveStream } from '../../core/live-stream';
import {
  AgentInfo,
  ChatGptAccess,
  CommandInfo,
  ContinueBody,
  ImageAttachment,
  KeyName,
  LifecycleAction,
  MessageResult,
  PendingRef,
  PermissionMode,
  SessionDetail,
  SessionRole,
  SessionSummary,
  WorkflowRun,
} from '../../core/models';
import { NoticeService } from '../../core/notice.service';
import { PendingService } from '../../core/pending.service';
import { RealtimeService } from '../../core/realtime.service';
import { SessionActionsService } from '../../core/session-actions.service';
import { TranscriptStore } from '../../core/transcript-store';
import {
  PauseBackground,
  PausePreview,
  normalizePausePreview,
  sessionPaused,
} from '../../core/usage-guard';
import { activityIsBusy, effortLabel, sessionName } from '../../shared/util';

export type SessionTab = 'chat' | 'agents' | 'changes' | 'info';
export type PickerKind = 'model' | 'effort' | 'mode' | 'rename';

/** How often (in poll ticks, 2 s each) the detail refreshes while Limited. */
const DETAIL_POLL_TICKS = 5;

/**
 * Everything the session page's parts share, provided once per page:
 * the session (live store, falling back to the REST detail for sessions
 * outside the active scope), its detail (agents, workflows, tasks, queue),
 * the transcript store and the owned live stream, and the actions (send,
 * interrupt, pickers, rename, lifecycle, keys). Actions report their outcome
 * through NoticeService and return whether they worked.
 */
@Injectable()
export class SessionContext {
  private api = inject(ApiService);
  private realtime = inject(RealtimeService);
  private pendings = inject(PendingService);
  private notices = inject(NoticeService);
  private auth = inject(AuthService);
  private actions = inject(SessionActionsService);
  private router = inject(Router);
  private zone = inject(NgZone);

  readonly id = signal('');
  private readonly live = computed(() => {
    const id = this.id();
    return this.realtime.sessions().find((s) => s.id === id);
  });
  readonly detail = signal<SessionDetail | null>(null);
  readonly session = computed<SessionSummary | undefined>(
    () => this.live() ?? this.detail() ?? undefined,
  );
  readonly caps = computed(() => this.session()?.control);
  /** Who answers in it, by name; ChatGPT's conversations (docs/CHATGPT.md)
   * have none of Claude Code's own settings and files. */
  readonly assistant = computed(() => assistantName(this.session()));
  readonly chatGpt = computed(() => isChatGpt(this.session()));
  /** Claude goes on with this conversation of ChatGPT's while that has no room:
   * what is said here goes there. */
  readonly goesToClaude = computed(() => !!this.session()?.wentOn?.now);
  readonly loading = signal(true);
  readonly loadError = signal('');
  /** The server said 404 (as opposed to not answering at all). */
  readonly notFound = signal(false);
  readonly store = signal<TranscriptStore | null>(null);
  readonly stream = signal<LiveStream | null>(null);

  readonly agents = signal<AgentInfo[]>([]);
  readonly workflows = signal<WorkflowRun[]>([]);
  readonly tasks = computed(() => this.detail()?.tasks ?? []);
  readonly queued = computed(() =>
    (this.detail()?.queuedMessages ?? []).filter((q) => q.status === 'queued'),
  );
  readonly pending = computed<PendingRef[]>(() => {
    const s = this.session();
    return s ? (s.pending ?? []).map((p) => ({ ...p, sessionId: s.id })) : [];
  });
  /** In a turn. A session that resumes by itself between turns
   * (`background`) takes a message like an idle one. */
  readonly busy = computed(() => {
    const s = this.session();
    return (
      !!s &&
      s.live &&
      s.status !== 'background' &&
      (s.status === 'working' || activityIsBusy(s.activity))
    );
  });
  readonly ended = computed(() => {
    const s = this.session();
    return !!s && !s.live && ['ended', 'failed', 'stopped', 'idle'].includes(s.status);
  });
  /** How a pause holds it (near a plan limit, or by hand). */
  readonly paused = computed(() => sessionPaused(this.session()));
  /** *Pause* can be asked for: it runs, Mother Claude reaches it, and no
   * pause by hand holds it yet. */
  readonly pauseOffered = computed(() => {
    const s = this.session();
    if (!s?.live || s.livesOn || isChatGpt(s)) return false;
    const p = this.paused();
    if (p?.kind === 'manual') return false;
    const ch = s.control?.channel;
    return s.owned || ch === 'owned' || ch === 'hooks' || ch === 'tmux';
  });
  readonly canAct = this.realtime.canAct;
  readonly canDangerous = this.auth.canDangerous;
  readonly isDesktop = this.auth.isDesktop;

  readonly tab = signal<SessionTab>('chat');
  /** A pending request to bring forward in the dock (`?pending=<id>`, e.g.
   * from a notification). Cleared once the dock showed it. */
  readonly focusPending = signal<string | null>(null);
  /** The composer asked the header to open a picker (`/model` etc.). */
  readonly openPicker = signal<PickerKind | null>(null);
  readonly terminalOpen = signal(false);
  /** Move data is open, for the session or its whole project (the header
   * hosts it; the Info tab opens it too). */
  readonly moveCopy = signal<'session' | 'project' | null>(null);
  /** The move to another computer is open: away, or back to this one (the
   * header hosts it, so it outlives the *Lives on …* banner that opens it
   * too; docs/PLAN-MACHINES.md §5.8). */
  readonly computerMove = signal<'away' | 'back' | null>(null);
  readonly composerFocused = signal(false);
  /** Text another part wants in the composer (e.g. unsent feedback). */
  readonly composerInsert = signal<{ text: string; at: number } | null>(null);
  /** *Schedule…* in the composer: open the scheduler with this prompt
   * (`mc-session-schedules`). */
  readonly scheduling = signal<{ prompt: string; at: number } | null>(null);
  /** The scheduler kept what the composer handed it (`prompt`, as handed):
   * the composer lets its draft go when it is still the same. */
  readonly scheduled = signal<{ prompt: string; at: number } | null>(null);
  /** *Pause*: what runs in it, for the person to confirm (`mc-pause-sheet`
   * shows it while set). */
  readonly pauseAsk = signal<PausePreview | null>(null);
  /** A pause or resume is on its way. */
  readonly pauseBusy = signal(false);
  /** `/` palette entries, loaded once per session. */
  readonly commands = signal<CommandInfo[] | null>(null);

  private subs = new Subscription();
  /** The `/commands` request in flight (a burst of keystrokes shares it). */
  private commandsLoading?: Promise<CommandInfo[]>;
  private tick = 0;
  private detailTimer?: ReturnType<typeof setTimeout>;

  constructor() {
    this.subs.add(
      this.realtime.agents$.subscribe((f) => {
        if (f.session !== this.id()) return;
        this.agents.set(f.agents ?? []);
        this.workflows.set(f.workflows ?? []);
      }),
    );
    this.subs.add(this.realtime.refetch$.subscribe(() => void this.refreshDetail()));
    // A command it runs, or a task it handed, on another computer changed
    // (a background task).
    this.subs.add(
      this.realtime.machines$.subscribe((f) => {
        if ((f.what === 'runs' || f.what === 'tasks') && this.id()) this.scheduleDetail();
      }),
    );
    this.subs.add(
      this.realtime.pollTick$.subscribe(() => {
        this.tick += 1;
        if (this.tick % DETAIL_POLL_TICKS === 0) void this.refreshDetail();
      }),
    );
    // New transcript records replace the live bubbles they finalise.
    effect(() => {
      const events = this.store()?.events() ?? [];
      untracked(() => {
        const stream = this.stream();
        if (stream && events.length) stream.settle(events.slice(-30));
      });
    });
    // Queue / agent / task counts moved: the detail's lists are stale.
    let lastSig = '';
    effect(() => {
      const s = this.live();
      const sig = s
        ? `${s.id}|${s.queued}|${s.agents?.running}|${s.agents?.backgroundRunning}|${s.agents?.workflowsRunning}|${s.pending?.length}`
        : '';
      if (!sig || sig === lastSig) return;
      const first = !lastSig || !lastSig.startsWith(`${s?.id}|`);
      lastSig = sig;
      if (!first) untracked(() => this.scheduleDetail());
    });
  }

  /** Switch to another session (the route reuses the page for /session/B).
   * Every session opens on Chat, where its requests and the composer are. */
  open(id: string): void {
    if (id === this.id()) return;
    this.close();
    this.id.set(id);
    this.tab.set('chat');
    this.focusPending.set(null);
    this.detail.set(null);
    this.loading.set(true);
    this.loadError.set('');
    this.notFound.set(false);
    this.agents.set([]);
    this.workflows.set([]);
    this.commands.set(null);
    this.commandsLoading = undefined;
    this.openPicker.set(null);
    this.terminalOpen.set(false);
    this.pauseAsk.set(null);
    if (!id) return;
    this.store.set(this.realtime.openTranscript(id));
    this.stream.set(new LiveStream(this.realtime, id, this.zone));
    void this.refreshDetail();
  }

  destroy(): void {
    this.close();
    this.subs.unsubscribe();
  }

  private close(): void {
    clearTimeout(this.detailTimer);
    this.store()?.destroy();
    this.stream()?.destroy();
    this.store.set(null);
    this.stream.set(null);
  }

  private scheduleDetail(): void {
    clearTimeout(this.detailTimer);
    this.detailTimer = setTimeout(() => void this.refreshDetail(), 600);
  }

  async refreshDetail(): Promise<void> {
    const id = this.id();
    if (!id) return;
    try {
      const d = await this.api.getSession(id);
      if (id !== this.id()) return;
      this.detail.set(d);
      this.pendings.putFromDetail(d);
      this.agents.set(d.agentsDetail ?? []);
      this.workflows.set(d.workflows ?? []);
      this.realtime.mergeSession(d);
      this.loadError.set('');
      this.notFound.set(false);
    } catch (e) {
      if (id !== this.id()) return;
      if (!this.live()) {
        // An unreachable Mac is not a missing session (a cold start from a
        // notification while the Mac sleeps); a reconnect retries (refetch$).
        const missing = e instanceof ApiError && e.status === 404;
        this.notFound.set(missing);
        this.loadError.set(missing ? tr('This session no longer exists.') : describeError(e).text);
      }
    } finally {
      if (id === this.id()) this.loading.set(false);
    }
  }

  loadCommands(): Promise<CommandInfo[]> {
    const have = this.commands();
    if (have) return Promise.resolve(have);
    if (this.commandsLoading) return this.commandsLoading;
    const id = this.id();
    const load = (async () => {
      let list: CommandInfo[];
      try {
        const res = await this.api.getCommands(id);
        list = (res.commands ?? []).filter((c) => c?.name);
      } catch {
        list = [];
      }
      if (id === this.id()) {
        this.commands.set(list);
        this.commandsLoading = undefined;
      }
      return list;
    })();
    this.commandsLoading = load;
    return load;
  }

  // ─────────────────────────────────────────────────────────── Actions

  /** Send a message. Resolves with the receipt, or null when it failed (the
   * caller keeps the text and offers Retry). */
  async send(text: string, images: ImageAttachment[] = []): Promise<MessageResult | null> {
    const id = this.id();
    try {
      const res = await this.api.sendMessage(id, {
        text,
        ...(images.length ? { images } : {}),
      });
      if (res?.delivery === 'queued' || res?.delivery === 'relayed') this.scheduleDetail();
      if (res?.session && res.session !== id && this.chatGpt()) {
        void this.actions.wentOn(id, res.session);
      }
      return res ?? { delivery: 'sent', messageId: '' };
    } catch (e) {
      const s = this.session();
      const sending = { prompt: text, ...(images.length ? { images } : {}) };
      if (!s || !this.actions.offerCopy(s, e, sending)) {
        this.notices.error(e, undefined, tr('Not sent'));
      }
      return null;
    }
  }

  /** Go on in a copy of a ChatGPT conversation: this one stays as it is. */
  copy(): Promise<string | null> {
    return this.continueHere({ fork: true });
  }

  /** Ended session: resume it here with this prompt. */
  async resumeWith(prompt: string): Promise<boolean> {
    const s = this.session();
    if (!s) return false;
    const id = await this.actions.continueHere(s, { prompt });
    return !!id;
  }

  continueHere(body: ContinueBody = {}): Promise<string | null> {
    const s = this.session();
    return s ? this.actions.continueHere(s, body) : Promise.resolve(null);
  }

  /** A session an earlier run of Mother Claude started (`takeOver`): its
   * old process stops, and the same session goes on here, waiting for a
   * message. */
  async takeOver(): Promise<boolean> {
    const s = this.session();
    if (!s) return false;
    const name = sessionName(s);
    try {
      const r = await this.api.takeOverLeftOver(s.id);
      this.notices.success(
        r.stopped
          ? tr('{name} goes on here. Its old process stopped, and with it: {what}.', {
              name,
              what: r.stopped,
            })
          : tr('{name} goes on here.', { name }),
      );
      await this.refreshDetail();
      return true;
    } catch (e) {
      this.notices.error(e, undefined, tr('Continue here'));
      return false;
    }
  }

  async interrupt(): Promise<boolean> {
    const next = this.caps()?.interrupt === 'next-tool';
    return this.run(
      () => this.api.interrupt(this.id()),
      next ? tr('Interrupt requested: it stops at the next tool call.') : tr('Interrupted.'),
      tr('Could not interrupt'),
    );
  }

  /** *Pause*: what runs in it first. Nothing important runs: it pauses at
   * once. Else the sheet explains what runs and asks (`pauseAsk`). */
  async pause(): Promise<void> {
    const id = this.id();
    if (!id || this.pauseBusy()) return;
    this.pauseBusy.set(true);
    try {
      const preview = await this.api.getPausePreview(id);
      if (id !== this.id()) return;
      if (!preview.can) {
        this.notices.warn(preview.why || tr('It can’t be paused now.'));
        return;
      }
      if (preview.confirm) {
        this.pauseAsk.set(preview);
        return;
      }
      await this.sendPause(id, { confirmed: false });
    } catch (e) {
      this.notices.error(e, undefined, tr('Could not pause'));
    } finally {
      this.pauseBusy.set(false);
    }
  }

  /** The sheet's answer: pause once its step is done, or `now`; its
   * background agents finish or stop with it. */
  async confirmPause(now: boolean, background: PauseBackground): Promise<boolean> {
    const id = this.id();
    if (!id || this.pauseBusy()) return false;
    this.pauseBusy.set(true);
    try {
      return await this.sendPause(id, { now, background, confirmed: true });
    } catch (e) {
      this.notices.error(e, undefined, tr('Could not pause'));
      return false;
    } finally {
      this.pauseBusy.set(false);
    }
  }

  /** *Pause now* while it waits for its safe moment: its step is cut off. */
  async pauseNow(): Promise<boolean> {
    return this.confirmPause(true, this.paused()?.background ?? 'wait');
  }

  private async sendPause(
    id: string,
    body: { now?: boolean; background?: PauseBackground; confirmed: boolean },
  ): Promise<boolean> {
    try {
      const paused = await this.api.pauseSession(id, body);
      this.pauseAsk.set(null);
      this.notices.success(
        paused?.state === 'pausing'
          ? paused.nextTool
            ? tr('Pausing: it stops at its next tool call.')
            : tr('Pausing: it stops once its current step is done.')
          : tr('Paused. It waits until you resume it.'),
      );
      return true;
    } catch (e) {
      // Work started meanwhile: the sheet shows what runs, and asks.
      if (e instanceof ApiError && e.code === 'confirm_pause' && e.extra['preview']) {
        this.pauseAsk.set(normalizePausePreview(e.extra['preview']));
        return false;
      }
      throw e;
    }
  }

  /** *Resume* this session alone: out of every pause that holds it (the
   * account's other sessions stay paused), told what stopped. While it
   * still waits for its moment, the pause is called off. */
  async resumePaused(): Promise<boolean> {
    const id = this.id();
    if (!id || this.pauseBusy()) return false;
    const wasPausing = this.paused()?.state === 'pausing';
    this.pauseBusy.set(true);
    try {
      const r = await this.api.resumeSession(id);
      if (r.error && r.kept) {
        this.notices.warn(
          tr(
            'Couldn’t reach it to resume it: {why} It stays paused with everything it held; try again once it can be reached.',
            { why: r.error },
          ),
        );
        return false;
      }
      if (r.error) {
        this.notices.warn(
          tr('Resumed, but telling it what stopped failed: {why}', { why: r.error }),
        );
      } else {
        this.notices.success(
          wasPausing
            ? tr('It won’t be paused.')
            : r.told
              ? tr('Resumed: Claude is told what stopped and goes on.')
              : tr('Resumed.'),
        );
      }
      return true;
    } catch (e) {
      this.notices.error(e, undefined, tr('Could not resume'));
      return false;
    } finally {
      this.pauseBusy.set(false);
    }
  }

  setModel(model: string): Promise<boolean> {
    return this.run(
      () => this.api.setModel(this.id(), model),
      tr('Model: {model}', { model }),
      tr('Model'),
    );
  }

  setEffort(effort: string): Promise<boolean> {
    return this.run(
      () => this.api.setEffort(this.id(), effort),
      tr('Effort: {effort}', { effort: tr(effortLabel(effort)) }),
      tr('Effort'),
    );
  }

  /** What a ChatGPT conversation may do: from its next turn on, and it says
   * so while one runs. */
  setAccess(access: ChatGptAccess, label: string): Promise<boolean> {
    const status = this.session()?.status;
    const runs = status === 'working' || status === 'waiting' || status === 'starting';
    return this.run(
      () => this.api.setAccess(this.id(), access),
      runs
        ? tr(
            'Access: {what}, from its next answer. The one it is working on keeps what it had: interrupt it to change that now.',
            { what: tr(label) },
          )
        : tr('Access: {what}', { what: tr(label) }),
      tr('Access'),
    );
  }

  setUltracode(enabled: boolean): Promise<boolean> {
    return this.run(
      () => this.api.setUltracode(this.id(), enabled),
      enabled ? tr('Ultracode on.') : tr('Ultracode off.'),
      'Ultracode',
    );
  }

  setThinking(enabled: boolean): Promise<boolean> {
    return this.run(
      () => this.api.setThinking(this.id(), enabled),
      enabled ? tr('Thinking on.') : tr('Thinking off.'),
      tr('Thinking'),
    );
  }

  /** The role a mode picked here is for too: the one the session plays in a
   * team — but for *Plan*, which is for one piece of work. */
  modeRole(mode: PermissionMode): SessionRole | undefined {
    return mode === 'plan' ? undefined : this.session()?.role;
  }

  /** `label`: the mode's name in English (`modeLabel`); shown translated. */
  setMode(mode: PermissionMode, label: string): Promise<boolean> {
    const onPrompt = this.caps()?.setMode === 'on-prompt';
    const name = tr(label);
    const role = this.modeRole(mode);
    if (role) return this.setRolesMode(mode, label, role);
    return this.run(
      () => this.api.setMode(this.id(), mode),
      onPrompt
        ? tr('Mode “{mode}” applies with your next message.', { mode: name })
        : tr('Mode: {mode}', { mode: name }),
      tr('Mode'),
    );
  }

  /** [`setMode`] of a session that plays `role`: the role keeps it, or the
   * notice says why it holds for this session alone. */
  private async setRolesMode(
    mode: PermissionMode,
    label: string,
    role: SessionRole,
  ): Promise<boolean> {
    const name = tr(label);
    try {
      const kept = (await this.api.setMode(this.id(), mode, true))?.role;
      if (kept?.kept) {
        this.notices.success(
          tr('Mode: {mode}. The {role} role keeps it when it starts again.', {
            mode: name,
            role: role.title,
          }),
        );
      } else {
        const why = kept?.message ?? '';
        this.notices.warn(
          tr('Mode: {mode}, until this session ends. The {role} role did not keep it: {why}', {
            mode: name,
            role: role.title,
            why,
          }),
        );
      }
      return true;
    } catch (e) {
      this.notices.error(e, () => void this.setMode(mode, label), tr('Mode'));
      return false;
    }
  }

  rename(name: string): Promise<boolean> {
    return this.run(() => this.api.rename(this.id(), name), tr('Renamed.'), tr('Rename'));
  }

  stopTask(taskId: string, label: string): Promise<boolean> {
    return this.run(
      () => this.api.stopTask(this.id(), taskId),
      tr('Asked “{label}” to stop.', { label }),
      tr('Could not stop'),
    );
  }

  /** Send now: the waiting message reaches Claude at once — the running
   * turn makes way for it (Claude Code stops or backgrounds its current
   * step) instead of Claude reading it after that step. */
  async sendNow(messageId: string): Promise<boolean> {
    const ok = await this.run(
      () => this.api.sendNow(this.id(), messageId),
      tr('Sent now: {assistant} reads it right away.', { assistant: this.assistant() }),
      tr('Could not send it now'),
    );
    if (ok) void this.refreshDetail();
    return ok;
  }

  async cancelQueued(messageId: string): Promise<boolean> {
    const ok = await this.run(
      () => this.api.cancelQueued(this.id(), messageId),
      tr('Taken back.'),
      tr('Could not take it back'),
    );
    if (ok) void this.refreshDetail();
    return ok;
  }

  sendKey(key: KeyName): Promise<boolean> {
    return this.run(() => this.api.sendKey(this.id(), key), '', tr('Key {key}', { key }));
  }

  async lifecycle(action: LifecycleAction): Promise<boolean> {
    const words: Record<LifecycleAction, string> = {
      stop: tr('Stop requested.'),
      respawn: tr('Restart requested.'),
      rm: tr('Removed.'),
    };
    // What failed, as the error's prefix: the button's name.
    const what: Record<LifecycleAction, string> = {
      stop: tr('Stop'),
      respawn: tr('Restart'),
      rm: tr('Remove'),
    };
    const ok = await this.run(
      () => this.api.lifecycle(this.id(), action),
      words[action],
      what[action],
    );
    if (ok && action === 'rm') void this.router.navigate(['/']);
    return ok;
  }

  private async run(fn: () => Promise<unknown>, ok: string, what: string): Promise<boolean> {
    try {
      await fn();
      if (ok) this.notices.success(ok);
      return true;
    } catch (e) {
      this.notices.error(e, () => void this.run(fn, ok, what), what);
      return false;
    }
  }
}
