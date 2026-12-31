import { Injectable, inject, signal } from '@angular/core';

import type { NewServer, ServerDefaults, ServerPatch } from './api-servers';
import type {
  ApiClientRoot,
  ApiClientView,
  ApiConversationFull,
  ApiConversationRow,
  ApiDeleteResult,
} from './claude-api';
import type {
  CapacityView,
  Classification,
  HostView,
  PolicyView,
  RoutingPolicy,
  RoutingReport,
  SettingsPatch,
} from './capacity';
import type {
  BrowserActivity,
  BrowserOverview,
  BrowserPairCode,
  BrowserSettingsPatch,
  GrantAction,
  SessionBrowserView,
  SiteMode,
} from './browser';
import { normalizeSessionBrowser } from './browser';
import { AuthService } from './auth.service';
import { ConfigService } from './config.service';
import { computerNoun, tr } from './i18n/i18n';
import { activeMock } from './mock/mock-api';
import type { DeleteBody } from './delete-data';
import type {
  AccountsTable,
  AskBody,
  AutostartView,
  QuitView,
  FoldersView,
  Grants,
  IntroduceResult,
  MachineAsk,
  MachinesSettingsPatch,
  MachinesSettingsView,
  MachinesView,
  NearbyMachine,
  SyncPair,
  SyncView,
  Readiness,
  RemoteCheckView,
  RemoteSessionsView,
  RootsChange,
  RootsView,
  SessionsChoiceView,
  SessionsShownMode,
  SetupView,
} from './machines';
import type { CopiesView, SessionCopiesView, TakeOverFromCopy } from './copies';
import type { MoveBody } from './move-data';
import {
  PermissionRule,
  PermissionRulePatch,
  PermissionsView,
  EverywhereBody,
  normalizePermissions,
  normalizeRule,
} from './permission-rules';
import {
  PausePreview,
  PauseRequest,
  ResumedSession,
  UsageGuardPatch,
  UsageGuardView,
  normalizePausePreview,
  normalizeResumed,
  normalizeUsageGuard,
  sessionPaused,
} from './usage-guard';
import {
  Repeat,
  ScheduledPrompt,
  SchedulePreview,
  SchedulesView,
  normalizePreview,
  normalizeSchedule,
  normalizeSchedules,
} from './schedules';
import { PinsView, normalizePins } from './pins';
import {
  ChatGptBrowser,
  ChatGptConversations,
  ChatGptFallback,
  ChatGptModel,
  ChatGptView,
  normalizeChatGpt,
  normalizeChatGptConversations,
  normalizeChatGptModels,
} from './chatgpt';
import type { AllResources } from './resources';
import { RestartsView, normalizeRestarts } from './restarts';
import { TeamApplication, normalizeApplication } from './application';
import {
  ActivityPage,
  ActivityQuery,
  TeamCosts,
  normalizeActivityPage,
  normalizeTeamCosts,
} from './activity';
import {
  Routine,
  RoutineBody,
  RoutineFiled,
  RoutineHistory,
  RoutinePatch,
  RoutinesList,
  normalizeRoutine,
  normalizeRoutineFiled,
  normalizeRoutineHistory,
  normalizeRoutines,
} from './routines';
import {
  ConnectorAdd,
  ConnectorCheck,
  ConnectorRef,
  ConnectorSignIn,
  DirectoryEntry,
  ExtensionAdd,
  ExtensionAdded,
  ExtensionRead,
  ExtensionRelease,
  ExtensionSettings,
  ReadProgress,
  SettingValues,
  normalizeAdded,
  normalizeCheck,
  normalizeEntry,
  normalizeExtensionRead,
  normalizeExtensionSettings,
  normalizeProgress,
  normalizeReleases,
  normalizeSignIn,
} from './plugin-directory';
import {
  CatalogView,
  OfferKind,
  PluginChange,
  PluginReload,
  PluginsView,
  ReloadAllResult,
  SessionPluginsView,
  normalizeCatalog,
  normalizeMcpServers,
  normalizePlugins,
  normalizeReload,
  normalizeReloadAll,
  normalizeSessionPlugins,
} from './plugins';
import {
  SessionSkillsView,
  SkillDone,
  SkillLook,
  SkillPlace,
  SkillRead,
  SkillSentFile,
  SkillSource,
  SkillsView,
  normalizeDone,
  normalizeLook,
  normalizeRead,
  normalizeSentFiles,
  normalizeSessionSkills,
  normalizeSkills,
  placeQuery,
} from './skills';
import type { MachineRun, RunsView } from './runs';
import type { HostedRolesView, MachineTask, TaskRemoved, TasksView } from './tasks';
import {
  MovePreflight,
  MoveRecord,
  SessionMoveBody,
  TakeOverReply,
  normalizeMove,
  normalizeMoves,
  normalizePreflight,
} from './moves';
import { asSources } from './teams';
import type {
  AnswerBody,
  AppliedSuggestion,
  ApplySuggestionBody,
  Decision,
  DeliverableView,
  MediaAddress,
  OpenedDeliverable,
  DiffQuery,
  GateView,
  GoalDraft,
  GoalPatch,
  GoalRetrospective,
  MessageSent,
  NewProject,
  NewProjectBody,
  ObservedEvent,
  RoleAdded,
  RoleChangeBody,
  RoleRequest,
  RoleRequestAnswer,
  RoleRunner,
  RoleStartResult,
  StartTeamBody,
  TaskDraft,
  TaskPatch,
  TeamMessage,
  TeamGoal,
  TeamMessageBody,
  TeamNeedOf,
  TeamPauseBody,
  TeamRevision,
  TeamRevisionRow,
  TeamTask,
  TeamTemplate,
  TeamView,
  TemplateEntry,
  TemplateReport,
  TemplateProposal,
  TemplateRevision,
  TemplateRevisionRow,
  VerdictDraft,
  WorkDiff,
  TeamSource,
} from './teams';
import type { ChecksAnswer } from './team-checks';
import type { RoleModels } from './role-models';
import type { TeamTool } from './team-tools';
import type { CopyBody, CopyPreview, LinkPlans, ProjectCopy, TeamRequest } from './team-links';
import {
  AccountDefaults,
  AccountPatch,
  AccountView,
  AccountsView,
  BackupIndex,
  BackupSettings,
  BackupView,
  BridgeDefaults,
  BridgeStatus,
  CaptureView,
  ChatGptAccess,
  CommandInfo,
  ContinueBody,
  DeviceInfo,
  DevicesList,
  DeviceUpdate,
  DiffBase,
  Fleet,
  ForeignControlStatus,
  GitOverview,
  Inbox,
  JobView,
  KeyName,
  LaunchDefaults,
  LifecycleAction,
  McpServerStatus,
  McpToolsStatus,
  MeInfo,
  MessageBody,
  MessageResult,
  NewAccount,
  PairCode,
  PairCodeRequest,
  PairExchangeBody,
  PairExchangeResult,
  PairPendingStatus,
  PassphraseChange,
  ModeResult,
  PermissionMode,
  PlanUsage,
  PlanUsageReply,
  ProjectInfo,
  PullSkip,
  PushPrefs,
  PushPrefsUpdate,
  PushSubscriptionBody,
  RemoteInfo,
  RemoteUpdate,
  RespondBody,
  SendNowResult,
  ServicesInfo,
  SessionAgents,
  SessionDetail,
  SessionPaused,
  SessionPushPref,
  SessionsPage,
  SessionsQuery,
  SignInBrowser,
  SpawnBody,
  TerminalText,
  TokenStatus,
  TranscriptPage,
  TranscriptQuery,
  UploadResult,
  VapidInfo,
} from './models';

/**
 * ApiService — the one typed REST client for the desktop webview and phone
 * browsers (design contract §4.5, §2.6, §2.8, §6). Every method returns a
 * Promise and rejects with an {@link ApiError}.
 *
 * Transport behaviour (applies to every call):
 * - `Authorization: Bearer <token>` whenever this client has a token.
 * - `ngrok-skip-browser-warning: 1` on every browser request, so a free ngrok
 *   tunnel's interstitial doesn't swallow API calls. (Skipped in the desktop
 *   webview, which always talks to localhost and never through a tunnel.)
 * - An HTML answer to an /api call means a tunnel interstitial is in the way:
 *   the call rejects with `kind: 'interstitial'` and {@link interstitial} flips
 *   to true (the shell tells the user to open the page once and reload).
 * - 401 ⇒ `kind: 'unauthorized'` and {@link AuthService.handleUnauthorized}
 *   (phones become "unpaired" and are routed to /pair).
 * - Error bodies `{"error":{"code","message","field?"}}` become
 *   `ApiError.code/message/field`; 429 carries `retryAfter` (seconds).
 * - In dev mock mode (`?mock=1`) requests go to the fixture backend instead.
 * - Another computer's client (`MachineApiService`, `machine-scope.ts`)
 *   sends the same paths through `/api/machines/<id>/proxy` and words that
 *   computer's refusals with its name ({@link MachineApiError}).
 *
 * Methods:
 *   Data      listSessions(q) · pollSessions(etag) · getSession(id) ·
 *             getTranscript(id, q) · fetchMedia(ref) · getSessionAgents(id) ·
 *             getFleet() · getTaskOutput(id, taskId) · getDiff(id, base?) ·
 *             getFilePatch(id, path, base?) · getFiles(id, q) ·
 *             getCommands(id) · getTerminal(id) · getMcp(id) · getProjects() ·
 *             getDefaults() · getInbox() · getServices()
 *   Control   spawnSession(body) · sendMessage(id, body) · uploadFile(id, f) ·
 *             cancelQueued(id, messageId) · sendNow(id, messageId) ·
 *             interrupt(id) · setModel(id, m) ·
 *             setMode(id, mode) · setEffort(id, e) · setUltracode(id, on) ·
 *             setThinking(id, on) · rename(id, name) ·
 *             stopTask(id, taskId) · respond(id, body) ·
 *             continueSession(id, body) · switchSessionAccount(id, body) ·
 *             cancelSessionSwitch(id) · sendKey(id, key) ·
 *             lifecycle(id, action)
 *   Permissions getPermissions() · setPermissionsPaused(paused) ·
 *             updatePermission(id, patch) · removePermission(id)
 *   Usage     getPlanUsage() · refreshPlanUsage(account?) ·
 *             setPlanUsageSettings(intervalSecs)
 *   Guard     getUsageGuard() · setUsageGuardSettings(patch) ·
 *             resumeUsagePause(pause?) · holdUsagePause(id, hold) ·
 *             dismissUsagePause(id) · getPausePreview(id) ·
 *             pauseSession(id, body) · resumeSession(id)
 *   Pins      getPins() · pinSession(id, machine?) · unpinSession(id, machine?)
 *   Restarts  getRestarts() · setRestartsKeepDays(days) · dismissRestart(id) ·
 *             dismissAllRestarts()
 *   Accounts  getAccounts() · addAccount(body) · updateAccount(id, patch) ·
 *             removeAccount(id) · setAccountDefaults(d) ·
 *             setCopyConsent(from, to, granted) · recheckAccount(id) ·
 *             loginAccount(id, consoleAccount?) · getAccount(id) ·
 *             getSignInBrowsers(id) · openSignIn(id, browser) ·
 *             sendSignInCode(id, code) · cancelSignIn(id) ·
 *             acceptIdentity(id) · getAccountToken(id) ·
 *             startTokenCapture(id) · sendTokenCode(id, code) ·
 *             pasteAccountToken(id, token) · cancelTokenCapture(id) ·
 *             installAccountHooks(id) · uninstallAccountHooks(id)
 *   Data      planMove(body) · startMove(body) · listDataJobs() ·
 *             getDataJob(id) · undoDataJob(id) · getDataProjects() ·
 *             planDelete(body) · startDelete(body) · revealSession(id) ·
 *             revealProject(account, cwd)
 *   Backup    getBackup() · setBackupSettings(patch) ·
 *             generateBackupPassphrase() · setBackupPassphrase(p) ·
 *             pushBackup(account?, force?) · getBackupIndex(account, into?) ·
 *             restoreBackup(body) · restoreBackupSettings(account) ·
 *             pullBackup(body) · addStorage(body) ·
 *             renameStorage(id, label) · removeStorage(id) ·
 *             getStorageIndex(storage, set) · getFolderPairs(refresh?) ·
 *             addFolderPair(body) · removeFolderPair(id)
 *   Pairing   createPairCode(req) · exchangePairCode(body) ·
 *             pollPairPending(pendingId, secret) · getMe() · unpairSelf()
 *   Devices   listDevices() · approvePair(id, fingerprint) · denyPair(id) ·
 *             revokeDevice(id) · updateDevice(id, patch)
 *   Remote    getRemote() · updateRemote(patch)
 *   Foreign   getForeignControl() · installForeignControl() ·
 *             uninstallForeignControl()
 *   Tools     getMcpTools(withPlugin?) · setMcpToolsEnabled(enabled)
 *   Push      getVapidKey() · pushSubscribe(sub) · pushUnsubscribe(endpoint) ·
 *             pushTest() · getPushPrefs() · setPushPrefs(prefs) ·
 *             setSessionPush(id, pref)
 *   Browser   getBrowser() · getBrowserActivity(session?) ·
 *             createBrowserPairCode() · revokeBrowser(id) ·
 *             setBrowserSite(origin, mode) · setBrowserSettings(patch) ·
 *             addBrowserGrant(action, origin) · removeBrowserGrant(id) ·
 *             stopBrowserSession(id) · resumeBrowserSession(id)
 *
 * `describeError(e)` turns any failure into one user-facing sentence (plus
 * a retry hint), so every page reports errors the same way.
 *   Bridge    getBridge() · startBridge(defaults) · stopBridge() ·
 *             setBridgeThread(threadId)
 *   Servers   addBridgeServer(body) · updateBridgeServer(id, patch) ·
 *             removeBridgeServer(id) · startBridgeServer(id, defaults) ·
 *             stopBridgeServer(id) · setBridgeServerThread(id, threadId)
 *   Machines  getMachines() · getResources() · freeHold(name, until) ·
 *             pollMachineSessions(etag) ·
 *             renameThisMachine(name) ·
 *             startPairing() · cancelPairing() · joinMachine(code, name?) ·
 *             confirmPairing(grants, digits?) · nearbyMachines() ·
 *             getMachinesSetup(fresh?) · recheckMachines() ·
 *             fixMachineCheck(check) · askMachineFix(machine, check) ·
 *             saveSetupProgress(step) · testMachines(machine?) ·
 *             getMachinesSettings() · saveMachinesSettings(patch) ·
 *             answerSettingsOffer(accept) · setMachinesEnabled(enabled) ·
 *             updateMachine(id, patch) · revokeMachine(id) ·
 *             revokeEverywhere(id) · introduceMachines(machine, with) ·
 *             answerIntroduction(id, accept) ·
 *             askMachine(machine, body) · answerMachineAsk(id, answer) ·
 *             getSync() · setSync(project, machine, on) · syncNow(id) ·
 *             resolveSync(id, keep) · getRuns() · getRun(id) ·
 *             cancelRun(id) ·
 *             getTasks() · getTask(id) · cancelTask(id) · removeTask(id) ·
 *             getHostedRoles() · stopHostedRole(binding) ·
 *             removeHostedRole(binding) ·
 *             getMachineAccounts() · getMachineFolders(fresh?) ·
 *             cloneHere(body) · checkProjectRemote(project) ·
 *             getRoots() · saveRoots(change) ·
 *             getSessionsChoice(machine) · setSessionsMode(machine, mode) ·
 *             setSessionSynced(machine, session, synced)
 *   Startup   getAutostart() · setAutostart(enabled) · getQuitSetting() ·
 *             setQuitSetting(ask)
 *   Moves     moveSessionPreflight(id, body) · moveSession(id, body) ·
 *             takeOverSession(id, self, opts?) · listMoves() · getMove(id) ·
 *             cancelMove(id) · undoMove(id) · retryMove(id) · removeMoveWorktree(id)
 *   Copies    getSessionCopies(id) · setSessionCopies(id, machines) ·
 *             getCopies() · removeCopy(id)
 */
@Injectable({ providedIn: 'root' })
export class ApiService {
  private config = inject(ConfigService);
  private auth = inject(AuthService);

  /** True once an /api call came back as an HTML page (tunnel interstitial). */
  readonly interstitial = signal(false);

  /** Put between `/api` and every path: '' here; another computer's client
   * (`machine-scope.ts`) sends through its proxy, `/machines/<id>/proxy`. */
  protected readonly scope: string = '';

  // ───────────────────────────────────────────────────────────────── Data

  listSessions(q: SessionsQuery = {}): Promise<SessionsPage> {
    return this.req<SessionsPage>(`/sessions${query({ ...q })}`);
  }

  /** Every session the filters match, by id, unpaged (*Select all*). */
  async listSessionIds(q: Omit<SessionsQuery, 'limit' | 'before'> = {}): Promise<string[]> {
    const v = await this.req<{ ids?: unknown }>(`/sessions${query({ ...q, view: 'ids' })}`);
    return Array.isArray(v?.ids) ? v.ids.filter((i): i is string => typeof i === 'string') : [];
  }

  /** Polling fallback: the active list with a conditional GET. Resolves to
   * null when the server answered 304 (nothing changed). */
  async pollSessions(etag?: string): Promise<{ page: SessionsPage; etag?: string } | null> {
    const res = await this.send(
      '/sessions?scope=active',
      { method: 'GET', headers: etag ? { 'If-None-Match': etag } : {} },
      { allowNotModified: true },
    );
    if (res.status === 304) return null;
    const page = ((await readJson(res)) as SessionsPage | null) ?? { sessions: [] };
    return { page, etag: res.headers.get('etag') ?? undefined };
  }

  getSession(id: string): Promise<SessionDetail> {
    return this.req<SessionDetail>(`/sessions/${enc(id)}`);
  }

  /** Newest-last page of normalised events; page back with `before`. */
  getTranscript(id: string, q: TranscriptQuery = {}): Promise<TranscriptPage> {
    return this.req<TranscriptPage>(`/sessions/${enc(id)}/transcript${query({ ...q })}`);
  }

  /** Fetch an image referenced by a UiEvent (`image.ref`), with auth. Use
   * `URL.createObjectURL` on the result; revoke it when done. `signal`
   * cancels the download (e.g. the row went away). */
  async fetchMedia(ref: string, signal?: AbortSignal): Promise<Blob> {
    const path = ref.startsWith('/api/') ? ref.slice(4) : ref;
    const res = await this.send(path, { method: 'GET', signal }, { accept: '*/*' });
    return res.blob();
  }

  getSessionAgents(id: string): Promise<SessionAgents> {
    return this.req<SessionAgents>(`/sessions/${enc(id)}/agents`);
  }

  /** Every running agent, grouped by session. */
  getFleet(): Promise<Fleet> {
    return this.req<Fleet>('/agents');
  }

  /** Tail of a background task's output (plain text). */
  async getTaskOutput(id: string, taskId: string): Promise<string> {
    const res = await this.send(`/sessions/${enc(id)}/tasks/${enc(taskId)}/output`, {
      method: 'GET',
    });
    const text = await res.text();
    if ((res.headers.get('content-type') ?? '').includes('json')) {
      try {
        const body = JSON.parse(text) as { text?: unknown; output?: unknown };
        if (typeof body.text === 'string') return body.text;
        if (typeof body.output === 'string') return body.output;
      } catch {
        /* not JSON after all */
      }
    }
    return text;
  }

  getDiff(id: string, base?: DiffBase): Promise<GitOverview> {
    return this.req<GitOverview>(`/sessions/${enc(id)}/diff${query({ base })}`);
  }

  getFilePatch(id: string, path: string, base?: DiffBase): Promise<{ patch: string | null }> {
    return this.req(`/sessions/${enc(id)}/file-patch${query({ path, base })}`);
  }

  /** `@` autocomplete: files in the session's cwd (fuzzy, ≤ 50). */
  getFiles(id: string, q: string): Promise<{ files: string[] }> {
    return this.req(`/sessions/${enc(id)}/files${query({ q })}`);
  }

  /** `/` palette. */
  getCommands(id: string): Promise<{ commands: CommandInfo[] }> {
    return this.req(`/sessions/${enc(id)}/commands`);
  }

  /** tmux pane capture / background job log. */
  async getTerminal(id: string): Promise<TerminalText> {
    const res = await this.send(`/sessions/${enc(id)}/terminal`, { method: 'GET' });
    const text = await res.text();
    if ((res.headers.get('content-type') ?? '').includes('json')) {
      try {
        const body = JSON.parse(text) as Partial<TerminalText>;
        return { text: typeof body.text === 'string' ? body.text : '', rows: body.rows };
      } catch {
        /* plain text after all */
      }
    }
    return { text };
  }

  /** MCP servers of an owned session. */
  async getMcp(id: string): Promise<{ servers: McpServerStatus[] }> {
    return { servers: normalizeMcpServers(await this.req<unknown>(`/sessions/${enc(id)}/mcp`)) };
  }

  /** Connect one of an owned session's MCP servers again: its servers
   * after. */
  async reconnectMcp(id: string, server: string): Promise<McpServerStatus[]> {
    return normalizeMcpServers(
      await this.post<unknown>(`/sessions/${enc(id)}/mcp/reconnect`, { server }),
    );
  }

  /** Turn one of an owned session's MCP servers on or off for it alone. */
  async setMcpEnabled(id: string, server: string, enabled: boolean): Promise<McpServerStatus[]> {
    return normalizeMcpServers(
      await this.post<unknown>(`/sessions/${enc(id)}/mcp/enabled`, { server, enabled }),
    );
  }

  /** A session's plugins, and how they are read again from here. */
  async getSessionPlugins(id: string): Promise<SessionPluginsView> {
    return normalizeSessionPlugins(await this.req<unknown>(`/sessions/${enc(id)}/plugins`));
  }

  /** The session reads its plugins again (`force`: even when its next
   * message then re-reads the whole conversation). */
  async reloadSessionPlugins(id: string, force = false): Promise<PluginReload> {
    return normalizeReload(
      await this.post<unknown>(`/sessions/${enc(id)}/plugins/reload`, force ? { force } : {}),
    );
  }

  /** The session loads the plugin in this folder too, until it ends. */
  async addSessionPlugin(id: string, path: string): Promise<PluginReload> {
    return normalizeReload(await this.post<unknown>(`/sessions/${enc(id)}/plugins/add`, { path }));
  }

  /** Projects for the New session picker. */
  getProjects(): Promise<{ projects: ProjectInfo[] }> {
    return this.req('/projects');
  }

  /** Launch defaults + available models/efforts (from the user's own settings). */
  /** Settings and models of an account (none: the Default's). */
  getDefaults(account?: string): Promise<LaunchDefaults> {
    const q = account ? `?account=${encodeURIComponent(account)}` : '';
    return this.req<LaunchDefaults>(`/defaults${q}`);
  }

  /** Every pending item across sessions. */
  getInbox(): Promise<Inbox> {
    return this.req<Inbox>('/inbox');
  }

  /** Daemon + MCP inventory (legacy Services screen). */
  getServices(): Promise<ServicesInfo> {
    return this.req<ServicesInfo>('/services');
  }

  // ────────────────────────────────────────────────────────────── Control

  /** Spawn an owned session (`bypassPermissions` needs a local/dangerous client). */
  spawnSession(body: SpawnBody): Promise<{ id: string }> {
    return this.post(`/sessions`, body);
  }

  sendMessage(id: string, body: MessageBody): Promise<MessageResult> {
    return this.post(`/sessions/${enc(id)}/message`, body);
  }

  /** Store a file next to the session (`<app data>/uploads/<session>/`) so
   * it can be referenced as `@<path>` — attachments for sessions that only
   * take text (relay, tmux) and for non-image files. */
  uploadFile(
    id: string,
    file: { name: string; mediaType: string; data: string },
  ): Promise<UploadResult> {
    return this.post(`/sessions/${enc(id)}/uploads`, file);
  }

  cancelQueued(id: string, messageId: string): Promise<void> {
    return this.req(`/sessions/${enc(id)}/queue/${enc(messageId)}`, { method: 'DELETE' });
  }

  /** Send now on a message waiting behind the running turn: the turn makes
   * way for it at once (sessions Mother Claude runs). */
  sendNow(id: string, messageId: string): Promise<SendNowResult> {
    return this.post(`/sessions/${enc(id)}/queue/${enc(messageId)}/send-now`, {});
  }

  interrupt(id: string): Promise<void> {
    return this.post(`/sessions/${enc(id)}/interrupt`, {});
  }

  setModel(id: string, model: string): Promise<void> {
    return this.post(`/sessions/${enc(id)}/model`, { model });
  }

  /** `forRole`: the role the session plays in a team keeps the mode at its
   * next starts too. */
  setMode(id: string, mode: PermissionMode, forRole = false): Promise<ModeResult | null> {
    return this.post(`/sessions/${enc(id)}/mode`, forRole ? { mode, forRole } : { mode });
  }

  setEffort(id: string, effort: string): Promise<void> {
    return this.post(`/sessions/${enc(id)}/effort`, { effort });
  }

  /** Owned sessions: ultracode on or off for the rest of the session (409
   * `not_supported` elsewhere; 422 with the CLI's refusal). */
  setUltracode(id: string, enabled: boolean): Promise<void> {
    return this.post(`/sessions/${enc(id)}/ultracode`, { enabled });
  }

  /** Owned sessions: thinking on or off (409 `not_supported` elsewhere). */
  setThinking(id: string, enabled: boolean): Promise<void> {
    return this.post(`/sessions/${enc(id)}/thinking`, { enabled });
  }

  rename(id: string, name: string): Promise<void> {
    return this.post(`/sessions/${enc(id)}/rename`, { name });
  }

  stopTask(id: string, taskId: string): Promise<void> {
    return this.post(`/sessions/${enc(id)}/tasks/${enc(taskId)}/stop`, {});
  }

  /** Answer a PendingItem (permission / question / plan / elicitation).
   * A late answer rejects with status 409, code `already_decided`. */
  respond(id: string, body: RespondBody): Promise<void> {
    return this.post(`/sessions/${enc(id)}/respond`, body);
  }

  /** Take over / fork a session into an owned one. Returns the id to open
   * (a live foreign session is always forked into a new id). */
  continueSession(id: string, body: ContinueBody = {}): Promise<{ id: string }> {
    return this.post(`/sessions/${enc(id)}/continue`, body);
  }

  /** Continue here a session an earlier run of Mother Claude started
   * (`control.takeOver`): its old process stops, and the same session goes
   * on here (`201 {id, stopped?}`: what stopped with it). */
  takeOverLeftOver(
    id: string,
    body: { prompt?: string } = {},
  ): Promise<{ id: string; stopped?: string | null }> {
    return this.post(`/sessions/${enc(id)}/take-over`, body);
  }

  /** Switch a session's account (docs/ACCOUNTS.md §15.1): `200 {id,
   * account, moved}`, or `202 {pending: true}` while its turn runs. */
  switchSessionAccount(
    id: string,
    body: { account: string; when?: 'idle' | 'now' },
  ): Promise<unknown> {
    return this.post(`/sessions/${enc(id)}/account`, body);
  }

  /** Cancel a switch waiting for the end of a turn. */
  cancelSessionSwitch(id: string): Promise<void> {
    return this.req(`/sessions/${enc(id)}/account`, { method: 'DELETE' });
  }

  /** tmux sessions only (local / allow-dangerous clients). */
  sendKey(id: string, key: KeyName): Promise<void> {
    return this.post(`/sessions/${enc(id)}/keys`, { key });
  }

  lifecycle(id: string, action: LifecycleAction): Promise<void> {
    return this.post(`/sessions/${enc(id)}/${action}`, {});
  }

  // ──────────────────────────────────────────────────────── Permissions

  /** `GET /api/permissions`: what Claude may do without asking, and
   * whether they are paused. */
  async getPermissions(): Promise<PermissionsView> {
    return normalizePermissions(await this.req<unknown>('/permissions'));
  }

  /** `PATCH /api/permissions {paused}`: ask for everything (the rules are
   * kept), or use them again. */
  async setPermissionsPaused(paused: boolean): Promise<PermissionsView> {
    const v = await this.req<unknown>('/permissions', {
      method: 'PATCH',
      body: JSON.stringify({ paused }),
    });
    return normalizePermissions(v);
  }

  /** `POST /api/permissions {kind: 'sessions', scope: 'computer',
   * ungated?, crossing?}`: every session here may talk to the others without asking
   * (`403 dangerous_blocked` without the dangerous right). Answers the
   * permission — the one already there when there is one. */
  async createPermission(body: EverywhereBody): Promise<PermissionRule> {
    const rule = normalizeRule(
      await this.req<unknown>('/permissions', {
        method: 'POST',
        body: JSON.stringify(body),
      }),
    );
    if (!rule) throw unreadable();
    return rule;
  }

  /** `PATCH /api/permissions/{id}`: its patterns, its scope or (talking to
   * sessions) `ungated` and `crossing` (`422 invalid_pattern`; `403 dangerous_blocked`
   * when it widens it without the dangerous right). */
  async updatePermission(id: string, patch: PermissionRulePatch): Promise<PermissionRule> {
    const rule = normalizeRule(
      await this.req<unknown>(`/permissions/${enc(id)}`, {
        method: 'PATCH',
        body: JSON.stringify(patch),
      }),
    );
    if (!rule) throw unreadable();
    return rule;
  }

  /** `DELETE /api/permissions/{id}`: answers what is left. */
  async removePermission(id: string): Promise<PermissionsView> {
    return normalizePermissions(
      await this.req<unknown>(`/permissions/${enc(id)}`, { method: 'DELETE' }),
    );
  }

  // ─────────────────────────────────────────────────────── Usage guard

  /** `GET /api/usage-guard`: pausing work near a plan limit — its settings,
   * and the pauses (active first). */
  async getUsageGuard(): Promise<UsageGuardView> {
    return normalizeUsageGuard(await this.req<unknown>('/usage-guard'));
  }

  /** `PUT /api/usage-guard/settings` (`422 invalid_settings`). */
  async setUsageGuardSettings(patch: UsageGuardPatch): Promise<UsageGuardView> {
    return normalizeUsageGuard(
      await this.req<unknown>('/usage-guard/settings', {
        method: 'PUT',
        body: JSON.stringify(patch),
      }),
    );
  }

  /** `POST /api/usage-guard/resume {pause?}`: *Resume now* — that pause (one
   * paused by hand resumes its session), or every active limit's. */
  async resumeUsagePause(pause?: string): Promise<UsageGuardView> {
    return normalizeUsageGuard(
      await this.req<unknown>('/usage-guard/resume', {
        method: 'POST',
        body: JSON.stringify(pause ? { pause } : {}),
      }),
    );
  }

  /** `POST /api/usage-guard/pauses/{id}/hold {hold}`: *Don't resume*, or
   * let it resume by itself again. */
  async holdUsagePause(id: string, hold: boolean): Promise<UsageGuardView> {
    return normalizeUsageGuard(
      await this.req<unknown>(`/usage-guard/pauses/${enc(id)}/hold`, {
        method: 'POST',
        body: JSON.stringify({ hold }),
      }),
    );
  }

  /** `DELETE /api/usage-guard/pauses/{id}`: forget it without resuming. A
   * pause Mother Claude kept for a session it could not reach hands its
   * messages over first: `409 confirm_drop` (with `messages`) while nothing
   * reaches the session, unless `drop`. */
  async dismissUsagePause(id: string, drop = false): Promise<UsageGuardView> {
    const q = drop ? '?drop=true' : '';
    return normalizeUsageGuard(
      await this.req<unknown>(`/usage-guard/pauses/${enc(id)}${q}`, { method: 'DELETE' }),
    );
  }

  /** `GET /api/sessions/{id}/pause`: what runs in it — the step, an answer
   * it waits for, its background work — before pausing it by hand. */
  async getPausePreview(id: string): Promise<PausePreview> {
    return normalizePausePreview(await this.req<unknown>(`/sessions/${enc(id)}/pause`));
  }

  /** `POST /api/sessions/{id}/pause`: pause it at its safe moment (`now`:
   * at once). `409 confirm_pause` (with `preview`) until `confirmed` while
   * work runs; `409 cannot_pause` says why; `409 already_paused`. Answers
   * how it is paused now. */
  async pauseSession(id: string, body: PauseRequest): Promise<SessionPaused | null> {
    const r = await this.post<{ paused?: unknown }>(`/sessions/${enc(id)}/pause`, body);
    return sessionPaused(r);
  }

  /** `POST /api/sessions/{id}/resume`: this session only — out of every
   * pause that holds it (the account's other sessions stay paused), told
   * what stopped. `409 not_paused`. */
  async resumeSession(id: string): Promise<ResumedSession> {
    return normalizeResumed(await this.post<unknown>(`/sessions/${enc(id)}/resume`, {}));
  }

  // ─────────────────────────────────────────────────────────── Pins

  /** `GET /api/pins`: the pinned sessions, in the order they were pinned. */
  async getPins(): Promise<PinsView> {
    return normalizePins(await this.req<unknown>('/pins'));
  }

  /** `PUT /api/pins/{id}?machine=`: pin a session (another computer's with
   * `machine`); pinned already: unchanged. */
  async pinSession(id: string, machine?: string | null): Promise<PinsView> {
    return normalizePins(
      await this.req<unknown>(`/pins/${enc(id)}${machineQuery(machine)}`, { method: 'PUT' }),
    );
  }

  /** `DELETE /api/pins/{id}?machine=`. */
  async unpinSession(id: string, machine?: string | null): Promise<PinsView> {
    return normalizePins(
      await this.req<unknown>(`/pins/${enc(id)}${machineQuery(machine)}`, { method: 'DELETE' }),
    );
  }

  // ─────────────────────────────────────── Sessions a restart stopped

  /** `GET /api/restarts`: how long they are kept, how many there are. */
  async getRestarts(): Promise<RestartsView> {
    return normalizeRestarts(await this.req<unknown>('/restarts'));
  }

  /** `PUT /api/restarts {keepDays}`: keep them that many days (1–365);
   * `null`: until continued or dismissed. A desktop or a paired device. */
  async setRestartsKeepDays(keepDays: number | null): Promise<RestartsView> {
    return normalizeRestarts(
      await this.req<unknown>('/restarts', { method: 'PUT', body: JSON.stringify({ keepDays }) }),
    );
  }

  /** `DELETE /api/sessions/{id}/restart`: it leaves *Stopped by a
   * restart* (false: it was not there). */
  async dismissRestart(id: string): Promise<boolean> {
    const r = await this.req<{ dismissed?: unknown }>(`/sessions/${enc(id)}/restart`, {
      method: 'DELETE',
    });
    return r?.dismissed === true;
  }

  /** `DELETE /api/restarts`: every one leaves the list; how many did. */
  async dismissAllRestarts(): Promise<number> {
    const r = await this.req<{ dismissed?: unknown }>('/restarts', { method: 'DELETE' });
    return typeof r?.dismissed === 'number' ? r.dismissed : 0;
  }

  // ─────────────────────────────────────────────────────────── Plugins

  /** `GET /api/plugins`: what is installed (seen from `project`) and the
   * marketplaces, for an account (none: the Default). */
  async getPlugins(opts: { account?: string; project?: string } = {}): Promise<PluginsView> {
    const q = new URLSearchParams();
    if (opts.account) q.set('account', opts.account);
    if (opts.project) q.set('project', opts.project);
    const qs = q.toString();
    return normalizePlugins(await this.req<unknown>(`/plugins${qs ? `?${qs}` : ''}`));
  }

  /** `GET /api/plugins/available?q=&kind=`: the plugins, connectors and
   * desktop extensions matching, the best name first, then the most used. */
  async searchPlugins(
    query: string,
    opts: { account?: string; kind?: OfferKind; again?: boolean } = {},
  ): Promise<CatalogView> {
    const q = new URLSearchParams({ q: query });
    if (opts.account) q.set('account', opts.account);
    if (opts.kind) q.set('kind', opts.kind);
    // The person asks once more for what could not be read just now.
    if (opts.again) q.set('again', 'true');
    return normalizeCatalog(await this.req<unknown>(`/plugins/available?${q.toString()}`));
  }

  /** Install a plugin (desktop). `409 confirm_command {command, sha256}`
   * when the marketplace runs a command for it: send again with
   * `acceptCommand`. */
  installPlugin(change: PluginChange): Promise<unknown> {
    return this.post('/plugins/install', change);
  }

  uninstallPlugin(change: PluginChange): Promise<unknown> {
    return this.post('/plugins/uninstall', change);
  }

  setPluginEnabled(change: PluginChange & { enabled: boolean }): Promise<unknown> {
    return this.post('/plugins/enabled', change);
  }

  updatePlugin(change: PluginChange): Promise<unknown> {
    return this.post('/plugins/update', change);
  }

  /** Add a marketplace: a GitHub owner/repo, a git URL or a folder. */
  addMarketplace(source: string, account?: string): Promise<unknown> {
    return this.post('/plugins/marketplaces', account ? { source, account } : { source });
  }

  removeMarketplace(name: string, account?: string): Promise<unknown> {
    const qs = account ? `?account=${enc(account)}` : '';
    return this.req(`/plugins/marketplaces/${enc(name)}${qs}`, { method: 'DELETE' });
  }

  /** Everything about a connector or an extension of Anthropic's directory. */
  async getDirectoryEntry(id: string): Promise<DirectoryEntry> {
    const e = normalizeEntry(await this.req<unknown>(`/plugins/directory/${enc(id)}`));
    if (!e) throw unreadable();
    return e;
  }

  /** Add a connector (desktop): the name it got, and whether it wants a
   * sign-in. */
  async addConnector(add: ConnectorAdd): Promise<{ name: string; signsIn: boolean }> {
    const r = await this.post<{ name?: unknown; signsIn?: unknown }>('/plugins/connectors', add);
    return { name: String(r?.name ?? ''), signsIn: r?.signsIn !== false };
  }

  /** Remove one, its sign-in with it (desktop). */
  removeConnector(which: ConnectorRef): Promise<unknown> {
    return this.post('/plugins/connectors/remove', which);
  }

  /** How one stands: Claude Code asks the service now (desktop). */
  async checkConnector(which: ConnectorRef): Promise<ConnectorCheck> {
    const c = normalizeCheck(await this.post<unknown>('/plugins/connectors/check', which));
    return c ?? { status: 'unknown' };
  }

  /** Claude Code opens the service's page and waits for the sign-in
   * (desktop). `409 sign_in_running`: another one is open. */
  async startConnectorSignIn(which: ConnectorRef): Promise<ConnectorSignIn> {
    const s = normalizeSignIn(await this.post<unknown>('/plugins/connectors/sign-in', which));
    if (!s) throw unreadable();
    return s;
  }

  /** The sign-in that runs, or ran last (desktop). */
  async getConnectorSignIn(): Promise<ConnectorSignIn | null> {
    const r = await this.req<{ signIn?: unknown }>('/plugins/connectors/sign-in');
    return normalizeSignIn(r?.signIn);
  }

  stopConnectorSignIn(): Promise<unknown> {
    return this.req('/plugins/connectors/sign-in', { method: 'DELETE' });
  }

  /** The versions of an extension its developers publish on GitHub
   * (desktop). */
  async getExtensionReleases(id: string): Promise<ExtensionRelease[]> {
    return normalizeReleases(await this.req<unknown>(`/plugins/directory/${enc(id)}/releases`));
  }

  /** Get an extension's files and say what it is (desktop); nothing is added
   * yet. `signal`: nobody waits for it any more. */
  async readExtension(
    source:
      { from: 'claudeApp'; id: string } | { from: 'github'; id: string; tag: string; file: string },
    signal?: AbortSignal,
  ): Promise<ExtensionRead> {
    return extensionRead(
      await this.req<unknown>('/plugins/extensions/read', {
        method: 'POST',
        body: JSON.stringify(source),
        signal,
      }),
    );
  }

  /** The same for a file the person chose; `id`: the entry it is for. */
  async readExtensionFile(file: Blob, id?: string, signal?: AbortSignal): Promise<ExtensionRead> {
    return extensionRead(
      await this.req<unknown>(`/plugins/extensions/file${id ? `?id=${enc(id)}` : ''}`, {
        method: 'POST',
        body: file,
        headers: { 'Content-Type': 'application/octet-stream' },
        signal,
      }),
    );
  }

  /** How far the read is that runs (desktop). */
  async getExtensionProgress(): Promise<ReadProgress | null> {
    return normalizeProgress(await this.req<unknown>('/plugins/extensions/read'));
  }

  /** What was read, once more: a program it needs may be here by now. */
  async lookAtExtension(read: string): Promise<ExtensionRead> {
    return extensionRead(await this.req<unknown>(`/plugins/extensions/read/${enc(read)}`));
  }

  /** What was read is not added. */
  dropExtension(read: string): Promise<unknown> {
    return this.req(`/plugins/extensions/read/${enc(read)}`, { method: 'DELETE' });
  }

  /** Add an extension, or put a newer version in its place (desktop). */
  async addExtension(add: ExtensionAdd): Promise<ExtensionAdded> {
    return normalizeAdded(await this.post<unknown>('/plugins/extensions', add));
  }

  /** An added extension's settings (desktop); a secret is only said to be
   * there. `again`: the program it needs is looked for now. */
  async getExtensionSettings(
    name: string,
    account?: string,
    again = false,
  ): Promise<ExtensionSettings> {
    const qs = query({ account, again: again || undefined });
    const s = normalizeExtensionSettings(
      await this.req<unknown>(`/plugins/extensions/${enc(name)}${qs}`),
    );
    if (!s) throw unreadable();
    return s;
  }

  /** Change them; a secret that is not given stays as it is. */
  async setExtensionSettings(
    name: string,
    settings: SettingValues,
    account?: string,
  ): Promise<ConnectorCheck | undefined> {
    const r = await this.req<{ check?: unknown }>(`/plugins/extensions/${enc(name)}`, {
      method: 'PUT',
      body: JSON.stringify(account ? { settings, account } : { settings }),
    });
    return normalizeCheck(r?.check);
  }

  // ──────────────────────────────────────────────────────────── Skills

  /** `GET /api/skills`: every skill, by where it applies (docs/SKILLS.md). */
  async getSkills(): Promise<SkillsView> {
    return normalizeSkills(await this.req<unknown>('/skills'));
  }

  /** A session's own skills, and what its project and account give it. */
  async getSessionSkills(id: string): Promise<SessionSkillsView> {
    return normalizeSessionSkills(await this.req<unknown>(`/sessions/${enc(id)}/skills`), id);
  }

  /** One skill with everything in it. */
  async getSkill(place: SkillPlace, name: string): Promise<SkillLook> {
    return normalizeLook(await this.req<unknown>(`/skills/skill?${placeQuery(place, { name })}`));
  }

  /** One of its files (`text` null for one that is no text). */
  getSkillFile(place: SkillPlace, name: string, path: string): Promise<{ text: string | null }> {
    return this.req(`/skills/file?${placeQuery(place, { name, path })}`);
  }

  /** Its files whole, to add it on another computer. */
  async getSkillFiles(place: SkillPlace, name: string): Promise<SkillSentFile[]> {
    return normalizeSentFiles(
      await this.req<unknown>(`/skills/files?${placeQuery(place, { name })}`),
    );
  }

  /** Read what a source holds; nothing is added yet. */
  async readSkills(source: SkillSource): Promise<SkillRead> {
    return normalizeRead(await this.post<unknown>('/skills/read', source));
  }

  /** One skill that was read, with everything in it. */
  async getReadSkill(read: string, index: number): Promise<SkillLook> {
    return normalizeLook(await this.req<unknown>(`/skills/read/${enc(read)}/${index}`));
  }

  getReadSkillFile(read: string, index: number, path: string): Promise<{ text: string | null }> {
    return this.req(`/skills/read/${enc(read)}/${index}/file?path=${enc(path)}`);
  }

  /** Add a skill that was read. `409 skill_exists` until `replace`. */
  async addSkill(body: {
    read: string;
    index: number;
    name: string;
    place: SkillPlace;
    replace?: boolean;
  }): Promise<SkillDone> {
    return normalizeDone(await this.post<unknown>('/skills', body));
  }

  /** Write its `SKILL.md` over. `409 skill_changed` when it is another one
   * than `rev` says. */
  async editSkill(body: {
    place: SkillPlace;
    name: string;
    rev: string;
    text: string;
  }): Promise<SkillDone> {
    return normalizeDone(
      await this.req<unknown>('/skills/skill', { method: 'PUT', body: JSON.stringify(body) }),
    );
  }

  /** Make it apply somewhere else (`keep`: there too). */
  async moveSkill(body: {
    from: SkillPlace;
    name: string;
    to: SkillPlace;
    keep?: boolean;
    replace?: boolean;
  }): Promise<SkillDone> {
    return normalizeDone(await this.post<unknown>('/skills/move', body));
  }

  async removeSkill(place: SkillPlace, name: string): Promise<SkillDone> {
    return normalizeDone(await this.post<unknown>('/skills/remove', { place, name }));
  }

  async undoSkill(change: string): Promise<SkillDone> {
    return normalizeDone(await this.post<unknown>('/skills/undo', { change }));
  }

  /** Load a running session's own skills now (`force`: also when that
   * changes its MCP servers). */
  async loadSessionSkills(id: string, force = false): Promise<SessionSkillsView> {
    return normalizeSessionSkills(
      await this.post<unknown>(`/sessions/${enc(id)}/skills/load`, force ? { force } : {}),
      id,
    );
  }

  /** Every session Mother Claude runs, between turns, reads its plugins
   * again. */
  async reloadPluginsEverywhere(account?: string, force = false): Promise<ReloadAllResult> {
    return normalizeReloadAll(
      await this.post<unknown>('/plugins/reload', {
        ...(account ? { account } : {}),
        ...(force ? { force } : {}),
      }),
    );
  }

  // ───────────────────────────────────────────────────────── Plan usage

  /** The server's last known plan usage (never triggers a read): the
   * Default account's, plus every other account's under `accounts`. */
  getPlanUsage(): Promise<PlanUsageReply> {
    return this.req<PlanUsageReply>('/usage');
  }

  /** Ask for a fresh reading now (the Default account's unless `account`
   * names another). 202 with the current state (`refreshing`); the result
   * arrives as a `planUsage` (or `accountUsage`) frame. Within a minute of
   * the last read: 429 with `retryAfter`. */
  refreshPlanUsage(account?: string): Promise<PlanUsage | null> {
    return this.post('/usage/refresh', account && account !== 'default' ? { account } : {});
  }

  /** Desktop only: seconds between reads, 0 (manual only), 180, 300 or 600. */
  setPlanUsageSettings(intervalSecs: number): Promise<PlanUsage | null> {
    return this.req('/usage/settings', { method: 'PUT', body: JSON.stringify({ intervalSecs }) });
  }

  // ─────────────────────────── Capacity, routing, budgets (docs/ROUTING.md)

  /** Memory, load and each live session's memory, with the estimate. */
  getHost(): Promise<HostView> {
    return this.req<HostView>('/host');
  }

  /** Caps and signals, who runs and who waits (and why), budgets, recent
   * routing decisions and the settings. */
  getCapacity(): Promise<CapacityView> {
    return this.req<CapacityView>('/capacity');
  }

  /** The desktop or a paired device: change some settings (`null` turns an
   * optional cap off; maps are replaced whole). 422 names the `field`. */
  setCapacitySettings(patch: SettingsPatch): Promise<CapacityView> {
    return this.req<CapacityView>('/capacity/settings', {
      method: 'PUT',
      body: JSON.stringify(patch),
    });
  }

  getRoutingPolicy(): Promise<PolicyView> {
    return this.req<PolicyView>('/routing/policy');
  }

  /** Desktop only: replace the routing policy (validated; 422 names the field). */
  setRoutingPolicy(policy: RoutingPolicy): Promise<PolicyView> {
    return this.req<PolicyView>('/routing/policy', {
      method: 'PUT',
      body: JSON.stringify(policy),
    });
  }

  /** Desktop only: back to the built-in policy. */
  resetRoutingPolicy(): Promise<PolicyView> {
    return this.req<PolicyView>('/routing/policy', { method: 'DELETE' });
  }

  /** Cost and outcomes of tasks over the last `days` (estimates). */
  getRoutingReport(days: number, project?: string): Promise<RoutingReport> {
    return this.req<RoutingReport>(`/routing/report${query({ days, project })}`);
  }

  /** The report as CSV text: by class × model × effort, or every task end. */
  async getRoutingReportCsv(
    days: number,
    rows: 'groups' | 'outcomes' = 'groups',
    project?: string,
  ): Promise<string> {
    const res = await this.send(
      `/routing/report.csv${query({ days, rows, project })}`,
      {},
      {
        accept: 'text/csv',
      },
    );
    return res.text();
  }

  /** The class a task would get (keyword rules; `haiku` asks Claude Haiku
   * when it is on, spending tokens). */
  classifyTask(title: string, goal: string, haiku = false): Promise<Classification> {
    return this.post<Classification>('/routing/classify', { title, goal, haiku });
  }

  // ───────────────────────────────────────────────────────────── Accounts

  /** Every Claude account, the defaults, copy consent and where secrets live
   * (any signed-in client; the desktop also gets a running sign-in's URL). */
  getAccounts(): Promise<AccountsView> {
    return this.req<AccountsView>('/accounts');
  }

  /** Desktop only: add an account (201). A pasted token travels once, in
   * this body, and goes straight to the Mac's secret store. */
  addAccount(body: NewAccount): Promise<AccountView> {
    return this.post<AccountView>('/accounts', body);
  }

  /** Desktop only: rename or recolour. */
  updateAccount(id: string, patch: AccountPatch): Promise<AccountView> {
    return this.req<AccountView>(`/accounts/${enc(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  /** Desktop only: forget an account (never its directory or its Anthropic
   * sign-in). 409 `account_in_use` while sessions Mother Claude started run
   * under it; 422 `default_account_fixed` for the Default. */
  removeAccount(id: string): Promise<void> {
    return this.req(`/accounts/${enc(id)}`, { method: 'DELETE' });
  }

  /** Desktop only: which account new sessions, the API and projects use. */
  setAccountDefaults(defaults: AccountDefaults): Promise<AccountDefaults> {
    return this.req<AccountDefaults>('/accounts/defaults', {
      method: 'PUT',
      body: JSON.stringify(defaults),
    });
  }

  /** Desktop only: remember (or forget) "copy from → to without asking". */
  setCopyConsent(from: string, to: string, granted: boolean): Promise<AccountsView> {
    return this.req<AccountsView>('/accounts/copy-consent', {
      method: 'PUT',
      body: JSON.stringify({ from, to, granted }),
    });
  }

  /** Check an account's sign-in again. */
  recheckAccount(id: string): Promise<AccountView> {
    return this.post<AccountView>(`/accounts/${enc(id)}/refresh`, {});
  }

  /** Desktop only: a browser sign-in for a directory account (or the
   * Default), opened on the Mac (202; `signingIn` until it lands).
   * `consoleAccount`: an Anthropic Console (API billing) sign-in. */
  loginAccount(id: string, consoleAccount = false): Promise<AccountView> {
    return this.post<AccountView>(
      `/accounts/${enc(id)}/login`,
      consoleAccount ? { console: true } : {},
    );
  }

  /** One account, with its sign-in's link in the desktop's own read. */
  getAccount(id: string): Promise<AccountView> {
    return this.req<AccountView>(`/accounts/${enc(id)}`);
  }

  /** Desktop only: the browsers a sign-in link may open in (§15.2). */
  getSignInBrowsers(id: string): Promise<unknown> {
    return this.req(`/accounts/${enc(id)}/sign-in/open`);
  }

  /** Desktop only: open the running sign-in's link in a browser (answers
   * `{signIn}`). */
  openSignIn(id: string, browser: SignInBrowser): Promise<unknown> {
    return this.post(`/accounts/${enc(id)}/sign-in/open`, { browser });
  }

  /** Desktop only: type the code the browser shows into the sign-in. */
  sendSignInCode(id: string, code: string): Promise<unknown> {
    return this.post(`/accounts/${enc(id)}/sign-in/code`, { code });
  }

  /** Desktop only: stop the account's sign-in (answers `{signIn}`). */
  cancelSignIn(id: string): Promise<unknown> {
    return this.req(`/accounts/${enc(id)}/sign-in`, { method: 'DELETE' });
  }

  /** Keep who the account signed in as (its identity warning goes). */
  acceptIdentity(id: string): Promise<AccountView> {
    return this.post<AccountView>(`/accounts/${enc(id)}/identity/accept`, {});
  }

  /** Desktop only: a token account's `setup-token` run (with its URL). */
  getAccountToken(id: string): Promise<TokenStatus> {
    return this.req<TokenStatus>(`/accounts/${enc(id)}/token`);
  }

  /** Desktop only: start `claude setup-token` (the browser opens on the Mac). */
  startTokenCapture(id: string): Promise<{ capture?: CaptureView }> {
    return this.post(`/accounts/${enc(id)}/token`, {});
  }

  /** Desktop only: type the code the browser shows into a running capture. */
  sendTokenCode(id: string, code: string): Promise<{ capture?: CaptureView }> {
    return this.post(`/accounts/${enc(id)}/token`, { code });
  }

  /** Desktop only: store a pasted token (sent once, in the body). */
  pasteAccountToken(id: string, token: string): Promise<AccountView> {
    return this.post<AccountView>(`/accounts/${enc(id)}/token`, { token });
  }

  /** Desktop only: stop a running capture. */
  cancelTokenCapture(id: string): Promise<{ capture?: CaptureView }> {
    return this.req(`/accounts/${enc(id)}/token`, { method: 'DELETE' });
  }

  /** Desktop only: the hooks plugin in a directory account's directory (422
   * `use_default_install` for the Default, `not_a_directory_account` for a
   * token account). */
  installAccountHooks(id: string): Promise<AccountView> {
    return this.post<AccountView>(`/accounts/${enc(id)}/hooks/install`, {});
  }

  uninstallAccountHooks(id: string): Promise<AccountView> {
    return this.post<AccountView>(`/accounts/${enc(id)}/hooks/uninstall`, {});
  }

  // ─────────────────────────────────────────── Moving and copying data

  /** What a move or copy would do, nothing done yet (`{plan}`;
   * docs/ACCOUNTS.md §13.4). A device needs the dangerous right for
   * `trust` and the settings or MCP customizations (403
   * `dangerous_blocked`). */
  planMove(body: MoveBody): Promise<{ plan: unknown }> {
    return this.post('/data/move', { ...body, dryRun: true });
  }

  /** Run it (202): one job per source location (`job` is the first). */
  startMove(body: MoveBody): Promise<{ jobs?: unknown[]; job?: unknown }> {
    return this.post('/data/move', { ...body, dryRun: false });
  }

  /** Running and recent data jobs (moves, copies, backups, restores, pulls). */
  listDataJobs(): Promise<{ jobs: JobView[] }> {
    return this.req('/data/jobs');
  }

  getDataJob(id: string): Promise<JobView> {
    return this.req<JobView>(`/data/jobs/${enc(id)}`);
  }

  /** Desktop only: put things back as they were (409 `undo_conflict` when
   * something it created was changed since). */
  undoDataJob(id: string): Promise<JobView> {
    return this.post<JobView>(`/data/jobs/${enc(id)}/undo`, {});
  }

  // ─────────────────────── Conversations on disk (docs/ACCOUNTS.md §14)

  /** Every project folder that holds conversations, in every account's
   * directory (`{projects}`). */
  getDataProjects(): Promise<unknown> {
    return this.req('/data/projects');
  }

  /** What a delete would take, nothing taken yet (`{plan}`). Deleting is a
   * dangerous action: 403 `dangerous_blocked` without the right. */
  planDelete(body: DeleteBody): Promise<{ plan: unknown }> {
    return this.post('/data/delete', { ...body, dryRun: true });
  }

  /** Run it (202): one job per directory (`job` is the first). */
  startDelete(body: DeleteBody): Promise<{ jobs?: unknown[]; job?: unknown }> {
    return this.post('/data/delete', { ...body, dryRun: false });
  }

  /** Desktop only: show the conversation's transcript in Finder, File
   * Explorer or the file manager (204). */
  revealSession(id: string): Promise<void> {
    return this.post(`/sessions/${enc(id)}/reveal`, {});
  }

  /** Desktop only: open a project's folder in an account's directory. */
  revealProject(account: string, cwd: string): Promise<void> {
    return this.post('/data/projects/reveal', { account, cwd });
  }

  // ─────────────────────────────────────────────────── Backup and sync

  getBackup(): Promise<BackupView> {
    return this.req<BackupView>('/backup');
  }

  /** Desktop only: send only what changes. */
  setBackupSettings(patch: Partial<BackupSettings>): Promise<BackupView> {
    return this.req<BackupView>('/backup/settings', {
      method: 'PUT',
      body: JSON.stringify(patch),
    });
  }

  /** Desktop only: a generated passphrase, answered this once and then only
   * in the Mac's Keychain. The caller shows it and forgets it. Every set in
   * the folder is re-keyed (`rekeyed`; `left`: sets of no account here it
   * could not open). A failure after some set has the new one carries
   * `error.applied: true` and, for a generated one, `error.passphrase`
   * ({@link ApiError.extra}). */
  generateBackupPassphrase(): Promise<PassphraseChange> {
    return this.post('/backup/passphrase', { generate: true });
  }

  /** Desktop only: the user's own passphrase (one line, at least 12
   * characters); answered and refused like {@link generateBackupPassphrase}. */
  setBackupPassphrase(passphrase: string): Promise<PassphraseChange> {
    return this.post('/backup/passphrase', { passphrase });
  }

  /** Back up one set, or every set (202 with the job ids; a token account's
   * set is the Default's, and a set being backed up already answers the
   * running job's id). `force`: a force backup — this Mac's copy replaces
   * the backup's wherever they differ (a device needs the dangerous right). */
  pushBackup(account?: string, force = false): Promise<{ jobs: string[] }> {
    return this.post('/backup/push', {
      ...(account ? { account } : {}),
      ...(force ? { force: true } : {}),
    });
  }

  /** A set's sessions compared with an account's directory (`into`,
   * default the set's own account). */
  getBackupIndex(account: string, into?: string): Promise<BackupIndex> {
    return this.req<BackupIndex>(`/backup/index${query({ account, into })}`);
  }

  /** Restore sessions of a set (202 with the job, or its id). `force`: one
   * the account has is replaced by the backup's copy (kept for undo). */
  restoreBackup(body: {
    account: string;
    into?: string;
    ids: string[];
    trust?: boolean;
    force?: boolean;
  }): Promise<{ job: JobView | string }> {
    return this.post('/backup/restore', body);
  }

  /** Desktop only: unpack the newest settings bundle for review. */
  restoreBackupSettings(account: string): Promise<{ folder: string }> {
    return this.post('/backup/restore', { account, config: true });
  }

  /** Pull one account's set, or every account's (202). `force`: the
   * backup's copy replaces this Mac's wherever they differ (kept for undo). */
  pullBackup(body: {
    account?: string;
    ids?: string[];
    trust?: boolean;
    force?: boolean;
  }): Promise<{ jobs: (JobView | string)[]; skipped?: (PullSkip | string)[] }> {
    return this.post('/backup/pull', body);
  }

  /** Add a folder that holds sets (201: the storage). */
  addStorage(body: { path: string; label?: string }): Promise<unknown> {
    return this.post('/backup/storage', body);
  }

  renameStorage(id: string, label: string): Promise<unknown> {
    return this.req(`/backup/storage/${enc(id)}`, {
      method: 'PATCH',
      body: JSON.stringify({ label }),
    });
  }

  /** Forget a storage: its files stay where they are. */
  removeStorage(id: string): Promise<void> {
    return this.req(`/backup/storage/${enc(id)}`, { method: 'DELETE' });
  }

  /** One set of a storage, with what each entry is (`archived`: in the
   * storage only). */
  getStorageIndex(storage: string, set: string): Promise<BackupIndex> {
    return this.req<BackupIndex>(`/backup/index${query({ storage, set })}`);
  }

  /** The folder pairs as the backups last said (`refresh`: read them again,
   * which opens every set). */
  getFolderPairs(refresh = false): Promise<unknown> {
    return this.req(`/backup/pairs${refresh ? '?refresh=true' : ''}`);
  }

  /** Pair this machine's folder with another machine's (201: the pairs). */
  addFolderPair(body: { folder: string; machine: string; otherFolder: string }): Promise<unknown> {
    return this.post('/backup/pairs', body);
  }

  /** Remove a folder pair from every backup (the pairs left). */
  removeFolderPair(id: string): Promise<unknown> {
    return this.req(`/backup/pairs/${enc(id)}`, { method: 'DELETE' });
  }

  // ────────────────────────────────────────────────────────────── Pairing

  /** Desktop: mint a single-use pairing code + QR for LAN or internet. A
   * paired device may mint a `self` code for its own Home Screen app. */
  createPairCode(req: PairCodeRequest): Promise<PairCode> {
    return this.post('/pair/codes', req);
  }

  /** Phone: trade a pairing code for a device token (no auth needed).
   * 201 ⇒ `{status:'paired'}`; 202 ⇒ `{status:'pending'}` (poll it). */
  async exchangePairCode(body: PairExchangeBody): Promise<PairExchangeResult> {
    const res = await this.send(
      '/pair/exchange',
      { method: 'POST', body: JSON.stringify(body) },
      { auth: false },
    );
    const data = (await readJson(res)) as Record<string, unknown> | null;
    if (res.status === 202 || (data && typeof data['pendingId'] === 'string')) {
      return {
        status: 'pending',
        pendingId: String(data?.['pendingId'] ?? ''),
        pollSecret: String(data?.['pollSecret'] ?? ''),
        fingerprint: String(data?.['fingerprint'] ?? ''),
      };
    }
    return {
      status: 'paired',
      deviceId: String(data?.['deviceId'] ?? ''),
      token: String(data?.['token'] ?? ''),
      name: String(data?.['name'] ?? body.deviceName),
    };
  }

  /** Phone: poll a pending internet pairing (the token is returned once). */
  pollPairPending(pendingId: string, secret: string): Promise<PairPendingStatus> {
    return this.req(`/pair/pending/${enc(pendingId)}`, {
      method: 'GET',
      headers: { 'X-Pair-Secret': secret },
      auth: false,
    });
  }

  getMe(): Promise<MeInfo> {
    return this.req<MeInfo>('/me');
  }

  /** A device unpairs itself (the server forgets its token). */
  unpairSelf(): Promise<void> {
    return this.req('/me', { method: 'DELETE' });
  }

  // ────────────────────────────────────────────────────────────── Devices

  listDevices(): Promise<DevicesList> {
    return this.req<DevicesList>('/devices');
  }

  /** Approve a pending pairing; `fingerprint` is the 4 digits the user
   * typed after reading them on the device. */
  approvePair(pendingId: string, fingerprint: string): Promise<void> {
    return this.post(`/devices/pending/${enc(pendingId)}/approve`, { fingerprint });
  }

  denyPair(pendingId: string): Promise<void> {
    return this.post(`/devices/pending/${enc(pendingId)}/deny`, {});
  }

  /** Revoking closes the device's sockets and drops its push subscriptions. */
  revokeDevice(id: string): Promise<void> {
    return this.req(`/devices/${enc(id)}`, { method: 'DELETE' });
  }

  updateDevice(id: string, patch: DeviceUpdate): Promise<DeviceInfo | null> {
    return this.req(`/devices/${enc(id)}`, { method: 'PATCH', body: JSON.stringify(patch) });
  }

  // ─────────────────────────────────────────────────────────────── Remote

  getRemote(): Promise<RemoteInfo> {
    return this.req<RemoteInfo>('/remote');
  }

  /** Resolves to the updated info when the server returns it, else null. */
  updateRemote(patch: RemoteUpdate): Promise<RemoteInfo | null> {
    return this.req(`/remote`, { method: 'PUT', body: JSON.stringify(patch) });
  }

  // ───────────────────────────────────────────────────── Foreign control

  getForeignControl(): Promise<ForeignControlStatus> {
    return this.req<ForeignControlStatus>('/control/foreign');
  }

  installForeignControl(): Promise<ForeignControlStatus | null> {
    return this.post('/control/foreign/install', {});
  }

  uninstallForeignControl(): Promise<ForeignControlStatus | null> {
    return this.post('/control/foreign/uninstall', {});
  }

  // ─────────────────────────────────────────── Claude Code tools (MCP)

  /** Mother Claude's MCP server: on/off, its tools, the last calls; on the
   * desktop also the installed plugin, unless `withPlugin` is false (a poll:
   * the plugin's state may ask the CLI). */
  getMcpTools(withPlugin = true): Promise<McpToolsStatus> {
    return this.req<McpToolsStatus>(withPlugin ? '/mcp' : '/mcp?plugin=false');
  }

  /** Turn the tools on or off for every session (desktop only). */
  setMcpToolsEnabled(enabled: boolean): Promise<McpToolsStatus> {
    return this.req<McpToolsStatus>('/mcp/settings', {
      method: 'PUT',
      body: JSON.stringify({ enabled }),
    });
  }

  // ───────────────────────────────────────────────────────────────── Push

  getVapidKey(): Promise<VapidInfo> {
    return this.req<VapidInfo>('/push/vapid');
  }

  pushSubscribe(sub: PushSubscriptionBody): Promise<void> {
    return this.post('/push/subscribe', sub);
  }

  pushUnsubscribe(endpoint: string): Promise<void> {
    return this.req('/push/subscribe', { method: 'DELETE', body: JSON.stringify({ endpoint }) });
  }

  pushTest(): Promise<void> {
    return this.post('/push/test', {});
  }

  getPushPrefs(): Promise<PushPrefs> {
    return this.req<PushPrefs>('/push/prefs');
  }

  /** Send only what changed: the server merges it. */
  setPushPrefs(prefs: PushPrefsUpdate): Promise<PushPrefs | null> {
    return this.req('/push/prefs', { method: 'PUT', body: JSON.stringify(prefs) });
  }

  /** Follow / mute one session's notifications (`null` = back to default). */
  setSessionPush(id: string, pref: SessionPushPref | null): Promise<PushPrefs | null> {
    return this.setPushPrefs({ sessions: { [id]: pref } });
  }

  /** Arm (or disarm) a one-shot "notify me when this turn finishes". */
  setTurnFinishedPush(id: string, on: boolean): Promise<PushPrefs | null> {
    return this.setPushPrefs({ turnFinished: { [id]: on } });
  }

  // ─────────────────────────────────────── The Claude HTTP bridge (/bridge)

  getBridge(): Promise<BridgeStatus> {
    return this.req<BridgeStatus>('/bridge');
  }

  /** Start the API with these defaults. Returns the new status. */
  /**
   * Start (or restart) the API. `openToTunnels`: true opens the port to
   * callers without a token, tunnels included (desktop app only); false closes
   * that opening; undefined keeps what `MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN` says.
   */
  startBridge(
    defaults: BridgeDefaults,
    openToTunnels?: boolean,
    key?: string,
    port?: number,
  ): Promise<BridgeStatus> {
    // `key`: absent keeps the server's key, '' takes it off, else the new
    // one; `port`: another port for the main server (docs/CLAUDE-API.md).
    return this.post<BridgeStatus>('/bridge/start', { defaults, openToTunnels, key, port });
  }

  stopBridge(): Promise<BridgeStatus> {
    return this.post<BridgeStatus>('/bridge/stop', {});
  }

  /** Change which conversation unaddressed messages join. */
  setBridgeThread(threadId: string | null): Promise<BridgeStatus> {
    return this.post<BridgeStatus>('/bridge/active-thread', { threadId });
  }

  /** Start a server whenever Mother Claude opens, or no longer (turning it
   * on: the desktop app only). The main server's whole status comes back. */
  setBridgeAutostart(server: string, on: boolean): Promise<BridgeStatus> {
    return this.post<BridgeStatus>('/bridge/autostart', { server, on });
  }

  // ─────────── The Claude API: keys, clients, conversations (docs/CLAUDE-API.md)

  listApiClients(): Promise<{ roots: ApiClientRoot[] }> {
    return this.req<{ roots: ApiClientRoot[] }>('/bridge/clients');
  }

  getApiClient(
    client: string,
    root: string,
  ): Promise<{ client: ApiClientView; conversations: ApiConversationRow[] }> {
    return this.req(`/bridge/clients/${enc(client)}?root=${enc(root)}`);
  }

  getApiConversation(id: string): Promise<ApiConversationFull> {
    return this.req<ApiConversationFull>(`/bridge/api-conversations/${enc(id)}`);
  }

  /** Forget conversations (their processes close); with `transcripts`, their
   * Claude Code transcripts go too, kept seven days for undo (dangerous). */
  deleteApiConversations(ids: string[], transcripts: boolean): Promise<ApiDeleteResult> {
    return this.post<ApiDeleteResult>('/bridge/api-conversations/delete', { ids, transcripts });
  }

  /** Everything of a client: its conversations and its folder's files. */
  deleteApiClient(client: string, root: string, transcripts: boolean): Promise<ApiDeleteResult> {
    return this.req<ApiDeleteResult>(
      `/bridge/clients/${enc(client)}?root=${enc(root)}&transcripts=${transcripts}`,
      { method: 'DELETE' },
    );
  }

  // ─────────── API servers besides the main one (docs/ACCOUNTS.md §13.5)
  // Each answers that server's status (`normalizeServer` reads it); the
  // main server keeps the routes above.

  /** Add a server (not started); `port` unset: the first free from 5613. */
  addBridgeServer(body: NewServer): Promise<unknown> {
    return this.post<unknown>('/bridge/servers', body);
  }

  /** Rename it, move it to another port, or change its defaults (a running
   * server restarts with them). */
  updateBridgeServer(id: string, patch: ServerPatch): Promise<unknown> {
    return this.req<unknown>(`/bridge/servers/${enc(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  /** Remove it (the server stops it first). */
  async removeBridgeServer(id: string): Promise<void> {
    await this.req<unknown>(`/bridge/servers/${enc(id)}`, { method: 'DELETE' });
  }

  /** Start (or restart) it with these defaults; `openToTunnels` as for
   * {@link startBridge} (desktop app only to open it). */
  startBridgeServer(
    id: string,
    defaults: ServerDefaults,
    openToTunnels?: boolean,
    key?: string,
  ): Promise<unknown> {
    return this.post<unknown>(`/bridge/servers/${enc(id)}/start`, {
      defaults,
      openToTunnels,
      key,
    });
  }

  stopBridgeServer(id: string): Promise<unknown> {
    return this.post<unknown>(`/bridge/servers/${enc(id)}/stop`, {});
  }

  /** Change which conversation its unaddressed messages join. */
  setBridgeServerThread(id: string, threadId: string | null): Promise<unknown> {
    return this.post<unknown>(`/bridge/servers/${enc(id)}/active-thread`, { threadId });
  }

  // ─────────────────────────── The browser extension (docs/BROWSER.md)

  /** Paired browsers, site modes, settings, grants, leases, approvals. */
  getBrowser(): Promise<BrowserOverview> {
    return this.req<BrowserOverview>('/browser');
  }

  /** Recent browser actions (no values), of one session or all. */
  getBrowserActivity(session?: string, limit = 100): Promise<{ entries: BrowserActivity[] }> {
    const q = new URLSearchParams({ limit: String(limit) });
    if (session) q.set('session', session);
    return this.req<{ entries: BrowserActivity[] }>(`/browser/activity?${q}`);
  }

  /** A pairing code for the extension (the desktop, or a granted device). */
  createBrowserPairCode(): Promise<BrowserPairCode> {
    return this.post<BrowserPairCode>('/browser/pair', {});
  }

  async revokeBrowser(id: string): Promise<void> {
    await this.req<unknown>(`/browser/browsers/${enc(id)}`, { method: 'DELETE' });
  }

  /** Set a site's mode; `null` removes its own (it follows the default). */
  setBrowserSite(origin: string, mode: SiteMode | null): Promise<BrowserOverview> {
    return this.req<BrowserOverview>('/browser/sites', {
      method: 'PUT',
      body: JSON.stringify({ origin, mode }),
    });
  }

  setBrowserSettings(patch: BrowserSettingsPatch): Promise<BrowserOverview> {
    return this.req<BrowserOverview>('/browser/settings', {
      method: 'PUT',
      body: JSON.stringify(patch),
    });
  }

  addBrowserGrant(action: GrantAction, origin: string): Promise<{ id: string }> {
    return this.post<{ id: string }>('/browser/grants', { action, origin });
  }

  async removeBrowserGrant(id: string): Promise<void> {
    await this.req<unknown>(`/browser/grants/${enc(id)}`, { method: 'DELETE' });
  }

  /** `GET /api/sessions/{id}/browser`: the browser tabs a session acts in
   * (another computer's session: through its proxy, with its See
   * permission). */
  async getSessionBrowser(id: string): Promise<SessionBrowserView> {
    return normalizeSessionBrowser(await this.req<unknown>(`/sessions/${enc(id)}/browser`));
  }

  /** Stop a session's browser use now (refused for a minute). */
  stopBrowserSession(id: string): Promise<unknown> {
    return this.post<unknown>(`/browser/sessions/${enc(id)}/stop`, {});
  }

  async resumeBrowserSession(id: string): Promise<void> {
    await this.req<unknown>(`/browser/sessions/${enc(id)}/resume`, { method: 'POST' });
  }

  // ─────────── Teams of sessions (docs/TEAMS.md): templates, teams, roles,
  // the board. Live changes come as `teams` frames (RealtimeService.teams$).

  getTeamTemplates(): Promise<{ templates: TemplateEntry[] }> {
    return this.req<{ templates: TemplateEntry[] }>('/team-templates');
  }

  /** What saving a template would say, without saving it. */
  validateTeamTemplate(template: unknown): Promise<{ ok: boolean } & TemplateReport> {
    return this.post<{ ok: boolean } & TemplateReport>('/team-templates/validate', template);
  }

  /** Save a new template; `proposal`: the proposed template it comes from,
   * which the save takes away. */
  createTeamTemplate(template: unknown, proposal?: string): Promise<TeamTemplate> {
    return this.post<TeamTemplate>('/team-templates', proposal ? { template, proposal } : template);
  }

  /** The templates sessions proposed, newest first. */
  teamTemplateProposals(): Promise<{ proposals: TemplateProposal[] }> {
    return this.req<{ proposals: TemplateProposal[] }>('/team-template-proposals');
  }

  /** Dismiss a proposed template: it is gone, nothing saved. */
  async dismissTeamTemplateProposal(id: string): Promise<void> {
    await this.req<unknown>(`/team-template-proposals/${enc(id)}`, { method: 'DELETE' });
  }

  saveTeamTemplate(id: string, template: unknown): Promise<TeamTemplate> {
    return this.req<TeamTemplate>(`/team-templates/${enc(id)}`, {
      method: 'PUT',
      body: JSON.stringify(template),
    });
  }

  async deleteTeamTemplate(id: string): Promise<void> {
    await this.req<unknown>(`/team-templates/${enc(id)}`, { method: 'DELETE' });
  }

  duplicateTeamTemplate(id: string, name?: string): Promise<TeamTemplate> {
    return this.post<TeamTemplate>(`/team-templates/${enc(id)}/duplicate`, { name });
  }

  /** The versions a template's saves replaced, the newest first. */
  teamTemplateRevisions(id: string): Promise<{ revisions: TemplateRevisionRow[] }> {
    return this.req<{ revisions: TemplateRevisionRow[] }>(`/team-templates/${enc(id)}/revisions`);
  }

  teamTemplateRevision(id: string, n: number): Promise<TemplateRevision> {
    return this.req<TemplateRevision>(`/team-templates/${enc(id)}/revisions/${n}`);
  }

  /** Version `n` saved again as the newest. */
  restoreTeamTemplateRevision(id: string, n: number): Promise<TeamTemplate> {
    return this.post<TeamTemplate>(`/team-templates/${enc(id)}/revisions/${n}/restore`, {});
  }

  /** A running team's settings its edits replaced, the newest first. */
  teamRevisions(id: string): Promise<{ revisions: TeamRevisionRow[] }> {
    return this.req<{ revisions: TeamRevisionRow[] }>(`/teams/${enc(id)}/revisions`);
  }

  teamRevision(id: string, n: number): Promise<TeamRevision> {
    return this.req<TeamRevision>(`/teams/${enc(id)}/revisions/${n}`);
  }

  getTeams(): Promise<{ teams: TeamView[] }> {
    return this.req<{ teams: TeamView[] }>('/teams');
  }

  getTeam(id: string): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}`);
  }

  /** Who would run each role that is ChatGPT's where a computer has it, for
   * a team started so. */
  async teamAssistants(
    body: Pick<StartTeamBody, 'template' | 'adapted' | 'project' | 'folders' | 'overrides'>,
  ): Promise<Record<string, RoleRunner>> {
    const v = await this.post<{ assistants?: Record<string, RoleRunner> }>(
      '/teams/assistants',
      body,
    );
    return v?.assistants ?? {};
  }

  startTeam(body: StartTeamBody): Promise<TeamView> {
    return this.post<TeamView>('/teams', body);
  }

  /** The sessions a team may ask without a card from now on, all of them. */
  setTeamSources(id: string, sources: readonly TeamSource[]): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/sources`, {
      method: 'PUT',
      body: JSON.stringify({ sources: asSources(sources) }),
    });
  }

  /** The tools of other apps a team started so would use, and whether the
   * accounts of its roles have the servers they come from. */
  async toolsBefore(
    body: Pick<
      StartTeamBody,
      'template' | 'adapted' | 'project' | 'account' | 'folders' | 'overrides' | 'spread'
    >,
  ): Promise<TeamTool[]> {
    return (await this.post<{ tools?: TeamTool[] }>('/teams/tools', body))?.tools ?? [];
  }

  /** What each role of a team started so would run with, by role. */
  async modelsBefore(
    body: Pick<
      StartTeamBody,
      'template' | 'adapted' | 'project' | 'account' | 'folders' | 'overrides' | 'quick'
    >,
  ): Promise<Record<string, RoleModels>> {
    return (
      (await this.post<{ roles?: Record<string, RoleModels> }>('/teams/models', body))?.roles ?? {}
    );
  }

  /** The tools of other apps a team's roles use, and which run without a
   * card. */
  async getTeamTools(id: string): Promise<TeamTool[]> {
    return (await this.req<{ tools?: TeamTool[] }>(`/teams/${enc(id)}/tools`))?.tools ?? [];
  }

  /** Those that run without a card from now on, all of them. */
  setTeamTools(id: string, allow: readonly string[]): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/tools`, {
      method: 'PUT',
      body: JSON.stringify({ allow }),
    });
  }

  /** Whether a team's workers that have not started yet spread over the
   * user's computers. */
  setTeamSpread(id: string, spread: boolean): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/spread`, {
      method: 'PUT',
      body: JSON.stringify({ spread }),
    });
  }

  /** Whether a team aims for a first version soon, or works with its usual
   * care. */
  setTeamQuick(id: string, quick: boolean): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/quick`, {
      method: 'PUT',
      body: JSON.stringify({ quick }),
    });
  }

  /** Whether a team's roles that run in Bypass permissions are never asked,
   * not even about dangerous actions (on: the dangerous right). */
  setTeamUnasked(id: string, unasked: boolean): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/unasked`, {
      method: 'PUT',
      body: JSON.stringify({ unasked }),
    });
  }

  /** A new project folder for a team (the desktop only): a git repository
   * with one empty commit, `name` inside `parent`. */
  createTeamProject(body: NewProjectBody): Promise<NewProject> {
    return this.post<NewProject>('/teams/projects', body);
  }

  /** What a copy of a project for a team would hold and take (the desktop
   * only). */
  previewCopy(body: CopyBody): Promise<CopyPreview> {
    return this.post<CopyPreview>('/teams/copies', { ...body, dryRun: true });
  }

  /** Make a copy of a project for a team: a local clone of the branch that
   * is checked out, without a remote (the desktop only). */
  makeCopy(body: CopyBody): Promise<ProjectCopy> {
    return this.post<ProjectCopy>('/teams/copies', body);
  }

  /** Who answers the plans of a team that works for another, and what it
   * owns. */
  changeTeamLink(
    id: string,
    body: { plans?: LinkPlans; owns?: string[]; mount?: string },
  ): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/link`, {
      method: 'PATCH',
      body: JSON.stringify(body),
    });
  }

  /** The teams a lead asked for, open and decided, newest first. */
  teamRequests(id: string): Promise<{ requests: TeamRequest[] }> {
    return this.req<{ requests: TeamRequest[] }>(`/teams/${enc(id)}/team-requests`);
  }

  /** Decline a team the lead asked for (starting it is what grants it). */
  declineTeamRequest(id: string, request: number, reason?: string): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/team-requests/${request}`, {
      allow: false,
      ...(reason ? { reason } : {}),
    });
  }

  /** Stop a team; `409 confirm_links` while another team waits for it, or
   * works for it, until `confirmLinks`. */
  stopTeam(id: string, confirmLinks = false): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/stop`, confirmLinks ? { confirmLinks } : {});
  }

  /** Start a stopped team again; one whose gate Mother Claude runs needs the
   * SHA-256 of the command the person confirmed (`409 confirm_command`). */
  resumeTeam(id: string, answers: ChecksAnswer = {}): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/resume`, answers);
  }

  /** Pause a running team: each of its sessions at its safe moment (`now`:
   * at once). `409 confirm_pause` (with `roles`) until `confirmed` while
   * work runs in them; `409 team_stopped`. Paused already, `now` stops the
   * sessions that still finish their step. */
  pauseTeam(id: string, body: TeamPauseBody): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/pause`, body);
  }

  /** A paused team goes on: its sessions resumed, told what stopped, and
   * what waited for its roles handed over. `409 not_paused`. */
  unpauseTeam(id: string): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/unpause`, {});
  }

  /** Every team of the application team `id` is in, at once. */
  async teamApplication(id: string): Promise<TeamApplication> {
    return normalizeApplication(await this.req<unknown>(`/teams/${enc(id)}/application`));
  }

  /** Every team of it that runs pauses, so that they go on together; `409
   * confirm_pause` (its `roles` each with their team) while work runs. */
  async pauseApplication(id: string, body: TeamPauseBody): Promise<TeamApplication> {
    return normalizeApplication(
      await this.post<unknown>(`/teams/${enc(id)}/application/pause`, body),
    );
  }

  /** The teams that were paused together go on. */
  async unpauseApplication(id: string): Promise<TeamApplication> {
    return normalizeApplication(
      await this.post<unknown>(`/teams/${enc(id)}/application/unpause`, {}),
    );
  }

  /** Every team of it stops. */
  async stopApplication(id: string): Promise<TeamApplication> {
    return normalizeApplication(await this.post<unknown>(`/teams/${enc(id)}/application/stop`, {}));
  }

  /** A team's routines, each whole, and its computer's zone. */
  async getRoutines(team: string): Promise<RoutinesList> {
    return normalizeRoutines(await this.req<unknown>(`/teams/${enc(team)}/routines`));
  }

  /** A new routine (`422 invalid_routine` / `invalid_task` say what is
   * wrong; `403 dangerous_blocked` for a team with a role that runs without
   * permission prompts). */
  async createRoutine(team: string, body: RoutineBody): Promise<Routine> {
    const r = normalizeRoutine(await this.post<unknown>(`/teams/${enc(team)}/routines`, body));
    if (!r) throw unreadable();
    return r;
  }

  /** When a routine would file next, as the team's computer counts it. */
  async previewRoutine(team: string, repeat: Repeat): Promise<SchedulePreview> {
    return normalizePreview(
      await this.post<unknown>(`/teams/${enc(team)}/routines/preview`, { repeat }),
    );
  }

  /** A routine's task, its times, on or off. */
  async updateRoutine(team: string, id: string, patch: RoutinePatch): Promise<Routine> {
    const r = normalizeRoutine(
      await this.req<unknown>(`/teams/${enc(team)}/routines/${enc(id)}`, {
        method: 'PATCH',
        body: JSON.stringify(patch),
      }),
    );
    if (!r) throw unreadable();
    return r;
  }

  /** Remove a routine: the routines left. */
  async removeRoutine(team: string, id: string): Promise<Routine[]> {
    const left = await this.req<unknown>(`/teams/${enc(team)}/routines/${enc(id)}`, {
      method: 'DELETE',
    });
    return normalizeRoutines(left).routines;
  }

  /** A routine's last runs, each filed one with its task and its cost. */
  async routineHistory(team: string, id: string): Promise<RoutineHistory> {
    return normalizeRoutineHistory(
      await this.req<unknown>(`/teams/${enc(team)}/routines/${enc(id)}/history`),
    );
  }

  /** *File now*: its task on the board at once, whatever its time and
   * whatever is open (`409 routine_not_filed` says why not). */
  async runRoutine(team: string, id: string): Promise<RoutineFiled> {
    return normalizeRoutineFiled(
      await this.post<unknown>(`/teams/${enc(team)}/routines/${enc(id)}/run`, {}),
    );
  }

  /** What happened in a team, newest first: its board's history and notes,
   * its thread, and what was done to the team itself; `before` the last
   * one's time for the next page (`422 invalid_kind`). */
  async getTeamActivity(team: string, q: ActivityQuery = {}): Promise<ActivityPage> {
    const params = query({ before: q.before, limit: q.limit, kind: q.kinds?.join(',') });
    return normalizeActivityPage(await this.req<unknown>(`/teams/${enc(team)}/activity${params}`));
  }

  /** What the work of each goal on a team's board cost, estimated. */
  async getTeamCosts(team: string): Promise<TeamCosts> {
    return normalizeTeamCosts(await this.req<unknown>(`/teams/${enc(team)}/costs`));
  }

  /** Forget a stopped team; `409 confirm_links` as for a stop. */
  async removeTeam(id: string, confirmLinks = false): Promise<void> {
    const q = confirmLinks ? '?confirmLinks=true' : '';
    await this.req<unknown>(`/teams/${enc(id)}${q}`, { method: 'DELETE' });
  }

  /** The team's template as it runs now: what a change starts from. */
  getTeamTemplate(id: string): Promise<TeamTemplate> {
    return this.req<TeamTemplate>(`/teams/${enc(id)}/template`);
  }

  /** Add a role to a running team; `account`: its own (absent: the
   * team's). */
  addTeamRole(id: string, added: RoleAdded): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/roles`, added);
  }

  /** Change a role of a running team: `role`, a merge patch on it (`null`
   * takes a field back); `account`, its own (`null`: the team's); `chosen`,
   * whether its model and effort are the person's choice for it. */
  changeTeamRole(id: string, role: string, change: RoleChangeBody): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/roles/${enc(role)}`, {
      method: 'PATCH',
      body: JSON.stringify(change),
    });
  }

  /** Remove a role from a running team (once nothing of it runs or waits). */
  removeTeamRole(id: string, role: string): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/roles/${enc(role)}`, { method: 'DELETE' });
  }

  /** Change a running team's settings (a merge patch); `answers`: the
   * SHA-256 of the commands Mother Claude is to run anew, confirmed, and
   * the computers its checks run on. */
  changeTeamSettings(
    id: string,
    patch: Record<string, unknown>,
    answers: ChecksAnswer = {},
  ): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/settings`, {
      method: 'PATCH',
      body: JSON.stringify({ ...patch, ...answers }),
    });
  }

  startTeamRole(id: string, role: string): Promise<RoleStartResult> {
    return this.post<RoleStartResult>(`/teams/${enc(id)}/roles/${enc(role)}/start`, {});
  }

  stopTeamRole(id: string, role: string): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/roles/${enc(role)}/stop`, {});
  }

  /** Claude keeps a role it has only while ChatGPT's plan is used up. */
  keepClaudeInRole(id: string, role: string): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/roles/${enc(role)}/keep`, {});
  }

  /** A running session takes the role: one started elsewhere goes on as it
   * runs; one Mother Claude runs is restarted as the role's session. */
  takeTeamRole(id: string, role: string, sessionId: string): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/roles/${enc(role)}/take`, { sessionId });
  }

  releaseTeamRole(id: string, role: string): Promise<TeamView> {
    return this.req<TeamView>(`/teams/${enc(id)}/roles/${enc(role)}/take`, { method: 'DELETE' });
  }

  getTeamTasks(id: string): Promise<{ tasks: TeamTask[] }> {
    return this.req<{ tasks: TeamTask[] }>(`/teams/${enc(id)}/tasks`);
  }

  /** One task of a team's board, as it is now. */
  getTeamTask(id: string, task: number): Promise<TeamTask> {
    return this.req<TeamTask>(`/teams/${enc(id)}/tasks/${task}`);
  }

  createTeamTask(id: string, draft: TaskDraft): Promise<TeamTask> {
    return this.post<TeamTask>(`/teams/${enc(id)}/tasks`, draft);
  }

  updateTeamTask(id: string, task: number, patch: TaskPatch): Promise<TeamTask> {
    return this.req<TeamTask>(`/teams/${enc(id)}/tasks/${task}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  /** Where the `n`th file a task delivered is played or saved from, for this
   * page alone and for a while: once it came, when another computer has it —
   * `told` how much of it has, asked again while it is `wanted`. On its way,
   * one that stops is fetched on from there, a few times without getting any
   * further. */
  async openTaskDeliverable(
    team: string,
    task: number,
    n: number,
    on: { told?: (share: number) => void; wanted?: () => boolean } = {},
  ): Promise<MediaAddress> {
    const { baseUrl } = await this.config.ensure();
    const path = `/teams/${enc(team)}/tasks/${task}/deliverables/${n}/open`;
    let [failed, most] = [0, -1];
    for (;;) {
      try {
        const o = await this.req<OpenedDeliverable>(path);
        if (o.url) return { url: o.url, src: `${baseUrl}${o.url}`, size: o.size ?? 0 };
        const share = o.coming?.size ? o.coming.have / o.coming.size : 0;
        if (share > most) [most, failed] = [share, 0];
        on.told?.(share);
      } catch (e) {
        if (most < 0 || !mayPass(e) || ++failed > OPEN_TRIES) throw e;
      }
      await new Promise((go) => setTimeout(go, 1000 * 2 ** failed));
      if (on.wanted && !on.wanted()) throw new NoLongerWanted();
    }
  }

  /** The whole file at such an address, for a player that could not read it
   * from there (a tunnel's own page in between, a certificate the player
   * does not take). */
  async fetchMediaFile(at: MediaAddress, signal?: AbortSignal): Promise<Blob> {
    const path = at.url.startsWith('/api/') ? at.url.slice(4) : at.url;
    const res = await this.send(path, { method: 'GET', signal }, { accept: '*/*' });
    return res.blob();
  }

  /** The `n`th file (from 1) a finished task names to deliver, as Mother
   * Claude shows it: the object its check recorded, else the file as it is
   * now; text or an image, or what it is besides. */
  getTaskDeliverable(id: string, task: number, n: number): Promise<DeliverableView> {
    return this.req<DeliverableView>(`/teams/${enc(id)}/tasks/${task}/deliverables/${n}`);
  }

  /** That file selected in Finder or File Explorer, where its role's folder
   * has it (the desktop only). */
  revealTaskDeliverable(id: string, task: number, n: number): Promise<void> {
    return this.post(`/teams/${enc(id)}/tasks/${task}/deliverables/${n}/reveal`, {});
  }

  /** What a task's work changed: the summary alone (`max: 0`), a file's
   * patch (`file`), or what changed since its last verdict (`from`). */
  getTaskDiff(id: string, task: number, q: DiffQuery = {}): Promise<WorkDiff> {
    return this.req<WorkDiff>(`/teams/${enc(id)}/tasks/${task}/diff${diffQuery(q)}`);
  }

  /** A task's last run of the team's gate and checks, and the end of its
   * log (or of `check`'s, which runs on another computer). */
  getTaskGate(id: string, task: number, check?: string): Promise<GateView> {
    return this.req<GateView>(`/teams/${enc(id)}/tasks/${task}/gate${query({ check })}`);
  }

  /** Run the team's gate on a task in review again (the dangerous right:
   * it runs code nobody approves at each run). */
  runTaskGate(id: string, task: number): Promise<TeamTask> {
    return this.post<TeamTask>(`/teams/${enc(id)}/tasks/${task}/gate`, {});
  }

  /** Stop a task's gate: its review goes on without it. */
  cancelTaskGate(id: string, task: number): Promise<TeamTask> {
    return this.req<TeamTask>(`/teams/${enc(id)}/tasks/${task}/gate`, { method: 'DELETE' });
  }

  /** A task's checks go on without a computer that keeps them waiting
   * (its id): no pass, and the task says who decided so. */
  skipTaskGate(id: string, task: number, machine: string): Promise<TeamTask> {
    return this.post<TeamTask>(`/teams/${enc(id)}/tasks/${task}/gate/skip`, { machine });
  }

  /** The last run of the checks on a goal's whole change, and the end of
   * its log (or of `check`'s, which runs on another computer). */
  getGoalGate(id: string, goal: number, check?: string): Promise<GateView> {
    return this.req<GateView>(`/teams/${enc(id)}/goals/${goal}/gate${query({ check })}`);
  }

  /** The checks on a goal's whole change go on without a computer that
   * keeps them waiting: the goal says so for good. */
  skipGoalGate(id: string, goal: number, machine: string): Promise<TeamGoal> {
    return this.post<TeamGoal>(`/teams/${enc(id)}/goals/${goal}/gate/skip`, { machine });
  }

  /** The `n`th file (from 1) a check made of a goal's whole change, to
   * save. */
  async fetchGoalPackage(id: string, goal: number, check: string, n: number): Promise<Blob> {
    const path = `/teams/${enc(id)}/goals/${goal}/packages/${enc(check)}/${n}`;
    const res = await this.send(path, { method: 'GET' }, { accept: '*/*' });
    return res.blob();
  }

  /** That file selected in Finder or File Explorer (the desktop only). */
  revealGoalPackage(id: string, goal: number, check: string, n: number): Promise<void> {
    return this.post(`/teams/${enc(id)}/goals/${goal}/packages/${enc(check)}/${n}/reveal`, {});
  }

  /** Stop the checks on a goal's whole change: its final review goes on
   * without them. */
  cancelGoalGate(id: string, goal: number): Promise<TeamGoal> {
    return this.req<TeamGoal>(`/teams/${enc(id)}/goals/${goal}/gate`, { method: 'DELETE' });
  }

  /** Your verdict on a task's work, at a stage that is yours or the
   * lead's (or on a task the lead reviews without stages). */
  reviewTeamTask(id: string, task: number, draft: VerdictDraft): Promise<TeamTask> {
    return this.post<TeamTask>(`/teams/${enc(id)}/tasks/${task}/review`, draft);
  }

  /** The goals of a team's board: the open ones oldest first, then the
   * ended ones newest first. */
  getTeamGoals(id: string): Promise<{ goals: TeamGoal[] }> {
    return this.req<{ goals: TeamGoal[] }>(`/teams/${enc(id)}/goals`);
  }
  /** One goal of a team's board, as it is now (with its plan's revision
   * while it plans). */
  getTeamGoal(id: string, goal: number): Promise<TeamGoal> {
    return this.req<TeamGoal>(`/teams/${enc(id)}/goals/${goal}`);
  }

  /** Add a goal to a team's board: the lead plans it. */
  createTeamGoal(id: string, draft: GoalDraft): Promise<TeamGoal> {
    return this.post<TeamGoal>(`/teams/${enc(id)}/goals`, draft);
  }

  /** Change a goal: approve its plan (`status: active`), cancel it, record
   * a ruling on it. */
  updateTeamGoal(id: string, goal: number, patch: GoalPatch): Promise<TeamGoal> {
    return this.req<TeamGoal>(`/teams/${enc(id)}/goals/${goal}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  /** Your answer to a question the lead asked on a goal: the options
   * picked (their numbers) and what you wrote. The lead hears it. */
  answerGoalQuestion(id: string, goal: number, q: number, body: AnswerBody): Promise<TeamGoal> {
    return this.post<TeamGoal>(`/teams/${enc(id)}/goals/${goal}/questions/${q}`, body);
  }

  /** How a goal went, computed at each read. */
  goalRetrospective(id: string, goal: number): Promise<GoalRetrospective> {
    return this.req<GoalRetrospective>(`/teams/${enc(id)}/goals/${goal}/retrospective`);
  }

  /** Apply a suggestion of the lead's as your own edit of the team. */
  applyGoalSuggestion(
    id: string,
    goal: number,
    s: number,
    body: ApplySuggestionBody,
  ): Promise<AppliedSuggestion> {
    return this.post<AppliedSuggestion>(
      `/teams/${enc(id)}/goals/${goal}/suggestions/${s}/apply`,
      body,
    );
  }

  /** Leave a suggestion of the lead's as it is. */
  dismissGoalSuggestion(id: string, goal: number, s: number): Promise<TeamGoal> {
    return this.post<TeamGoal>(`/teams/${enc(id)}/goals/${goal}/suggestions/${s}/dismiss`, {});
  }

  /** Send a plan the lead asked you to approve back to it, saying what to
   * change. */
  sendBackTeamGoal(id: string, goal: number, note: string): Promise<TeamGoal> {
    return this.post<TeamGoal>(`/teams/${enc(id)}/goals/${goal}/send-back`, { note });
  }

  /** What a goal's work changed as a whole: from where its plan was
   * approved to the tip of the team's branch (`max: 0`: the summary only;
   * `file`: that file's patch). */
  getGoalDiff(id: string, goal: number, q: DiffQuery = {}): Promise<WorkDiff> {
    return this.req<WorkDiff>(`/teams/${enc(id)}/goals/${goal}/diff${diffQuery(q)}`);
  }

  /** Your verdict in a goal's final review, at whatever stage it waits. */
  reviewTeamGoal(id: string, goal: number, draft: VerdictDraft): Promise<TeamGoal> {
    return this.post<TeamGoal>(`/teams/${enc(id)}/goals/${goal}/review`, draft);
  }

  /** The rulings recorded on a team's board, oldest first: those on a goal
   * (or on its tasks), or on a task, when named. */
  getTeamDecisions(
    id: string,
    of: { goal?: number; task?: number } = {},
  ): Promise<{ decisions: Decision[] }> {
    const q = new URLSearchParams();
    if (of.goal !== undefined) q.set('goal', String(of.goal));
    if (of.task !== undefined) q.set('task', String(of.task));
    const query = q.toString();
    return this.req<{ decisions: Decision[] }>(
      `/teams/${enc(id)}/decisions${query ? `?${query}` : ''}`,
    );
  }

  /** The team's thread: what its roles and the user wrote to each other,
   * oldest first (the last 200). */
  getTeamMessages(id: string): Promise<{ messages: TeamMessage[] }> {
    return this.req<{ messages: TeamMessage[] }>(`/teams/${enc(id)}/messages`);
  }

  /** Write in the team's thread: to a role, to the lead (`lead`) or to every
   * role (`all`). A role without permission prompts takes it only from a
   * caller with the dangerous right. */
  sendTeamMessage(id: string, body: TeamMessageBody): Promise<MessageSent> {
    return this.post<MessageSent>(`/teams/${enc(id)}/messages`, body);
  }

  /** Agent-team events interactive sessions reported (observe only). */
  getTeamEvents(): Promise<{ events: ObservedEvent[] }> {
    return this.req<{ events: ObservedEvent[] }>('/teams/events');
  }

  /** What every running team waits for from you, oldest first
   * (docs/TEAMS.md "What needs you"). */
  getTeamNeeds(): Promise<{ needs: TeamNeedOf[] }> {
    return this.req<{ needs: TeamNeedOf[] }>('/teams/needs');
  }

  /** The roles a team's lead asked for, newest first: the open ones and the
   * last answers. */
  getRoleRequests(id: string): Promise<{ requests: RoleRequest[] }> {
    return this.req<{ requests: RoleRequest[] }>(`/teams/${enc(id)}/role-requests`);
  }

  /** Grant or decline a role the lead asked for: granted, it joins the
   * team as any role added to it would. */
  answerRoleRequest(id: string, request: number, answer: RoleRequestAnswer): Promise<TeamView> {
    return this.post<TeamView>(`/teams/${enc(id)}/role-requests/${request}`, answer);
  }

  // ─── Machines: your other computers (docs/PLAN-MACHINES.md) ─────────────

  getMachines(): Promise<MachinesView> {
    return this.req<MachinesView>('/machines');
  }

  /** What each of the user's computers has, this one included. */
  getResources(): Promise<AllResources> {
    return this.req<AllResources>('/machines/resources');
  }

  /** Whoever has the thing `name` alone on this computer has it no more, if it
   * is still as shown (`until`). */
  freeHold(name: string, until: number): Promise<unknown> {
    return this.post('/machines/holds/free', { name, until });
  }

  /** Polling fallback: the other computers' sessions as this computer last
   * heard them, with a conditional GET. Resolves to null when the server
   * answered 304 (nothing changed). */
  async pollMachineSessions(
    etag?: string,
  ): Promise<{ view: RemoteSessionsView; etag?: string } | null> {
    const res = await this.send(
      '/machines/sessions',
      { method: 'GET', headers: etag ? { 'If-None-Match': etag } : {} },
      { allowNotModified: true },
    );
    if (res.status === 304) return null;
    const view = ((await readJson(res)) as RemoteSessionsView | null) ?? {
      enabled: false,
      machines: [],
    };
    return { view, etag: res.headers.get('etag') ?? undefined };
  }

  /** Desktop: this computer's name as the others see it. */
  renameThisMachine(name: string): Promise<MachinesView> {
    return this.req<MachinesView>('/machines/self', {
      method: 'PATCH',
      body: JSON.stringify({ name }),
    });
  }

  /** Desktop: a new pairing code (replacing any pairing in progress). */
  startPairing(): Promise<MachinesView> {
    return this.post<MachinesView>('/machines/pair', {});
  }

  /** Desktop: cancel the pairing in progress (the other side is told). */
  cancelPairing(): Promise<MachinesView> {
    return this.req<MachinesView>('/machines/pair', { method: 'DELETE' });
  }

  /** Desktop: join the computer showing `code`; `name` names this one. */
  joinMachine(code: string, name?: string): Promise<MachinesView> {
    return this.post<MachinesView>('/machines/join', name ? { code, name } : { code });
  }

  /** Desktop: the numbers match — with what the other may do here (and the
   * typed digits when it joined over the internet). */
  confirmPairing(grants: Grants, digits?: string): Promise<MachinesView> {
    return this.post<MachinesView>('/machines/confirm', digits ? { grants, digits } : { grants });
  }

  /** Desktop: computers on this network showing a pairing code. */
  nearbyMachines(): Promise<{ machines: NearbyMachine[] }> {
    return this.req<{ machines: NearbyMachine[] }>('/machines/nearby');
  }

  /** Every computer's checks; `fresh` runs them again first. */
  getMachinesSetup(fresh = false): Promise<SetupView> {
    return this.req<SetupView>(`/machines/setup${query({ fresh: fresh || undefined })}`);
  }

  /** Desktop: run every check again, here and on the paired computers. */
  recheckMachines(): Promise<SetupView> {
    return this.post<SetupView>('/machines/setup/check', {});
  }

  /** Desktop: run a check's fix on this computer. */
  fixMachineCheck(check: string): Promise<SetupView> {
    return this.post<SetupView>('/machines/setup/fix', { check });
  }

  /** Desktop: ask another computer to show one of its fixes to whoever is
   * at it. */
  askMachineFix(machine: string, check: string): Promise<{ asked: boolean }> {
    return this.post<{ asked: boolean }>('/machines/setup/ask', { machine, check });
  }

  /** Desktop: the setup step left at (null when it is done). */
  saveSetupProgress(step: number | null): Promise<MachinesView> {
    return this.req<MachinesView>('/machines/setup/progress', {
      method: 'PUT',
      body: JSON.stringify({ step }),
    });
  }

  /** Desktop: the readiness test with one computer, or every one. */
  testMachines(machine?: string): Promise<{ results: Readiness[] }> {
    return this.post<{ results: Readiness[] }>('/machines/test', machine ? { machine } : {});
  }

  /** The options with every project's own. */
  getMachinesSettings(): Promise<MachinesSettingsView> {
    return this.req<MachinesSettingsView>('/machines/settings');
  }

  /** Desktop: the relay, keeping awake, the code options, and projects'
   * own (a file to carry needs the dangerous right). */
  saveMachinesSettings(patch: MachinesSettingsPatch): Promise<MachinesSettingsView> {
    return this.req<MachinesSettingsView>('/machines/settings', {
      method: 'PUT',
      body: JSON.stringify(patch),
    });
  }

  /** Desktop: ask another computer for a fix or an asked action (*Sign
   * in…*, *Add the account*, *Clone it*): shown there, done only when
   * someone there confirms. */
  askMachine(machine: string, body: AskBody): Promise<{ asked: boolean; ask?: MachineAsk | null }> {
    return this.post<{ asked: boolean; ask?: MachineAsk | null }>('/machines/setup/ask', {
      machine,
      ...body,
    });
  }

  /** Desktop: confirm (run) or decline what another computer asked. */
  answerMachineAsk(
    id: string,
    answer: 'confirm' | 'decline',
  ): Promise<{ ask: MachineAsk | null; next: string | null }> {
    return this.post<{ ask: MachineAsk | null; next: string | null }>(`/machines/asks/${enc(id)}`, {
      answer,
    });
  }

  /** Every computer's accounts, matched by name. */
  /** `GET /api/machines/sync`: the projects kept in sync with another
   * computer, and how each stands. */
  getSync(): Promise<SyncView> {
    return this.req<SyncView>('/machines/sync');
  }

  /** `PUT /api/machines/sync`: on asks the other computer (its desktop
   * confirms there); off is at once here, and the other is told. */
  setSync(project: string, machine: string, on: boolean): Promise<SyncView> {
    return this.req<SyncView>('/machines/sync', {
      method: 'PUT',
      body: JSON.stringify({ project, machine, on }),
    });
  }

  /** `POST /api/machines/sync/{id}/now`: a step now. */
  syncNow(id: string): Promise<SyncPair> {
    return this.post<SyncPair>(`/machines/sync/${enc(id)}/now`, {});
  }

  /** `POST /api/machines/sync/{id}/resolve`: the other side's state is kept
   * under a ref and put back, then the kept side's lands. */
  resolveSync(id: string, keep: 'here' | 'there'): Promise<SyncPair> {
    return this.post<SyncPair>(`/machines/sync/${enc(id)}/resolve`, { keep });
  }

  /** `GET /api/sessions/{id}/copies`: the computers it keeps a copy on,
   * and how each copy stands (docs/PLAN-MACHINES.md §5.9). */
  getSessionCopies(id: string): Promise<SessionCopiesView> {
    return this.req<SessionCopiesView>(`/sessions/${enc(id)}/copies`);
  }

  /** `PUT /api/sessions/{id}/copies`: its own choice of computers, or
   * `null` to follow its project's. A computer left out drops its copy. */
  setSessionCopies(id: string, machines: string[] | null): Promise<SessionCopiesView> {
    return this.req<SessionCopiesView>(`/sessions/${enc(id)}/copies`, {
      method: 'PUT',
      body: JSON.stringify({ machines }),
    });
  }

  /** `GET /api/machines/copies`: the copies held here, and this
   * computer's kept on others. */
  getCopies(): Promise<CopiesView> {
    return this.req<CopiesView>('/machines/copies');
  }

  /** `DELETE /api/machines/copies/{id}` (`held.…` here, `kept.…` there):
   * answers the list. */
  removeCopy(id: string): Promise<CopiesView> {
    return this.req<CopiesView>(`/machines/copies/${enc(id)}`, { method: 'DELETE' });
  }

  /** `GET /api/machines/runs`: runs on other computers, both ways. */
  getRuns(): Promise<RunsView> {
    return this.req<RunsView>('/machines/runs');
  }

  /** `GET /api/machines/runs/{id}`: one run whole (its output's last 64 KiB). */
  getRun(id: string): Promise<MachineRun> {
    return this.req<MachineRun>(`/machines/runs/${enc(id)}`);
  }

  /** `POST /api/machines/runs/{id}/cancel`: stops it, there or here. */
  cancelRun(id: string): Promise<MachineRun> {
    return this.post<MachineRun>(`/machines/runs/${enc(id)}/cancel`, {});
  }

  /** `GET /api/machines/tasks`: tasks handed to other computers, and
   * taken from them. */
  getTasks(): Promise<TasksView> {
    return this.req<TasksView>('/machines/tasks');
  }

  /** `GET /api/machines/tasks/{id}`: one task whole (its text, summary,
   * branch). */
  getTask(id: string): Promise<MachineTask> {
    return this.req<MachineTask>(`/machines/tasks/${enc(id)}`);
  }

  /** `POST /api/machines/tasks/{id}/cancel`: stops its session, there or
   * here. */
  cancelTask(id: string): Promise<MachineTask> {
    return this.post<MachineTask>(`/machines/tasks/${enc(id)}/cancel`, {});
  }

  /** `DELETE /api/machines/tasks/{id}`: removes an ended task (its
   * worktree there; never its branch here). */
  removeTask(id: string): Promise<TaskRemoved> {
    return this.req<TaskRemoved>(`/machines/tasks/${enc(id)}`, { method: 'DELETE' });
  }

  /** `GET /api/machines/roles`: the team roles this computer runs for
   * other computers' leads. */
  getHostedRoles(): Promise<HostedRolesView> {
    return this.req<HostedRolesView>('/machines/roles');
  }

  /** `POST /api/machines/roles/{binding}/stop`: stops one's session here
   * (its lead starts it again when it has work). */
  stopHostedRole(binding: string): Promise<unknown> {
    return this.post<unknown>(`/machines/roles/${enc(binding)}/stop`, {});
  }

  /** `DELETE /api/machines/roles/{binding}`: removes one here (its
   * session, worktree and record). */
  removeHostedRole(binding: string): Promise<{ removed: boolean }> {
    return this.req<{ removed: boolean }>(`/machines/roles/${enc(binding)}`, {
      method: 'DELETE',
    });
  }

  getMachineAccounts(): Promise<AccountsTable> {
    return this.req<AccountsTable>('/machines/accounts');
  }

  /** Desktop: repositories matched by origin with every computer's. */
  getMachineFolders(fresh = false): Promise<FoldersView> {
    return this.req<FoldersView>(`/machines/folders${query({ fresh: fresh || undefined })}`);
  }

  /** Desktop: `git clone` a repository into a folder of a root here. */
  cloneHere(body: {
    origin: string;
    root: string;
    rel: string;
  }): Promise<{ cloned: boolean; folder: string }> {
    return this.post<{ cloned: boolean; folder: string }>('/machines/clone', body);
  }

  /** Desktop: whether a project's remote answers without a prompt, here
   * and where a root maps it. */
  checkProjectRemote(project: string): Promise<RemoteCheckView> {
    return this.post<RemoteCheckView>('/machines/setup/remote', { project });
  }

  /** The roots: one folder per computer. */
  getRoots(): Promise<RootsView> {
    return this.req<RootsView>('/roots');
  }

  /** Add, change and remove roots, all or nothing. */
  saveRoots(change: RootsChange): Promise<RootsView> {
    return this.req<RootsView>('/roots', { method: 'PUT', body: JSON.stringify(change) });
  }

  /** Desktop: take or leave another computer's suggested settings. */
  answerSettingsOffer(accept: boolean): Promise<MachinesView> {
    return this.post<MachinesView>('/machines/settings/offer', { accept });
  }

  /** Desktop: turn Machines on (refused while a required check fails:
   * `409 machines_blocked` with `blockers`) or off. */
  setMachinesEnabled(enabled: boolean): Promise<MachinesView> {
    return this.post<MachinesView>('/machines/enable', { enabled });
  }

  /** Desktop: rename a paired computer here (`''` gives back its own name),
   * or change what it may do here. */
  updateMachine(id: string, patch: { name?: string; grants?: Grants }): Promise<MachinesView> {
    return this.req<MachinesView>(`/machines/${enc(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  /** Desktop: forget a paired computer and cut its connections. */
  revokeMachine(id: string): Promise<MachinesView> {
    return this.req<MachinesView>(`/machines/${enc(id)}`, { method: 'DELETE' });
  }

  /** Desktop: *Revoke everywhere* — revoke it here and ask every other
   * paired computer to (an offline one when it is back); the view's
   * `revocations` say which took it. */
  revokeEverywhere(id: string): Promise<MachinesView> {
    return this.post<MachinesView>(`/machines/${enc(id)}/revoke-everywhere`, {});
  }

  /** Which of a paired computer's sessions show here, and every one of
   * them as last heard (the hidden ones too). */
  getSessionsChoice(machine: string): Promise<SessionsChoiceView> {
    return this.req<SessionsChoiceView>(`/machines/${enc(machine)}/sessions/sync`);
  }

  /** The desktop or a paired device: every session of it shows here but
   * the ones stopped (`all`), or only the ones chosen. */
  setSessionsMode(machine: string, mode: SessionsShownMode): Promise<SessionsChoiceView> {
    return this.req<SessionsChoiceView>(`/machines/${enc(machine)}/sessions/sync`, {
      method: 'PUT',
      body: JSON.stringify({ mode }),
    });
  }

  /** The desktop or a paired device: one of its sessions shows here, or
   * stops showing (nothing changes on that computer). */
  setSessionSynced(machine: string, session: string, synced: boolean): Promise<SessionsChoiceView> {
    return this.post<SessionsChoiceView>(
      `/machines/${enc(machine)}/sessions/sync/${enc(session)}`,
      { synced },
    );
  }

  /** Desktop: introduce two paired computers to each other — `machine`
   * dials `with`; each pairs only once its own desktop confirmed. */
  introduceMachines(machine: string, withMachine: string): Promise<IntroduceResult> {
    return this.post<IntroduceResult>('/machines/introduce', { machine, with: withMachine });
  }

  /** Desktop: accept an introduction (this side of the pairing starts) or
   * decline it (the other computer is told). */
  answerIntroduction(id: string, accept: boolean): Promise<MachinesView> {
    return this.post<MachinesView>(`/machines/introductions/${enc(id)}`, { accept });
  }

  /** *Start Mother Claude when you sign in, in the tray*. */
  getAutostart(): Promise<AutostartView> {
    return this.req<AutostartView>('/app/autostart');
  }

  /** Desktop: switch it (the system's login item). */
  setAutostart(enabled: boolean): Promise<AutostartView> {
    return this.req<AutostartView>('/app/autostart', {
      method: 'PUT',
      body: JSON.stringify({ enabled }),
    });
  }

  // ─────────── Scheduled prompts (claude::schedule, Help › Schedule a prompt)

  /** `GET /api/sessions/{id}/schedules`: its scheduled prompts. */
  async getSchedules(session: string): Promise<SchedulesView> {
    return normalizeSchedules(await this.req<unknown>(`/sessions/${enc(session)}/schedules`));
  }

  /** `GET /api/schedules`: every session's scheduled prompts on this
   * computer (Sessions › Scheduled). */
  async getAllSchedules(): Promise<SchedulesView> {
    return normalizeSchedules(await this.req<unknown>('/schedules'));
  }

  /** `POST /api/sessions/{id}/schedules`: a new one (`422` says what is
   * wrong with it). */
  async createSchedule(session: string, prompt: string, repeat: Repeat): Promise<ScheduledPrompt> {
    const s = normalizeSchedule(
      await this.post<unknown>(`/sessions/${enc(session)}/schedules`, { prompt, repeat }),
    );
    if (!s) throw unreadable();
    return s;
  }

  /** `POST /api/sessions/{id}/schedules/preview`: its next times. */
  async previewSchedule(session: string, repeat: Repeat): Promise<SchedulePreview> {
    return normalizePreview(
      await this.post<unknown>(`/sessions/${enc(session)}/schedules/preview`, { repeat }),
    );
  }

  /** `PATCH /api/sessions/{id}/schedules/{sid}`: its prompt, its times, on
   * or paused. */
  async updateSchedule(
    session: string,
    id: string,
    patch: { prompt?: string; repeat?: Repeat; enabled?: boolean },
  ): Promise<ScheduledPrompt> {
    const s = normalizeSchedule(
      await this.req<unknown>(`/sessions/${enc(session)}/schedules/${enc(id)}`, {
        method: 'PATCH',
        body: JSON.stringify(patch),
      }),
    );
    if (!s) throw unreadable();
    return s;
  }

  /** `DELETE /api/sessions/{id}/schedules/{sid}`: answers what is left. */
  async deleteSchedule(session: string, id: string): Promise<SchedulesView> {
    return normalizeSchedules(
      await this.req<unknown>(`/sessions/${enc(session)}/schedules/${enc(id)}`, {
        method: 'DELETE',
      }),
    );
  }

  /** `POST /api/sessions/{id}/schedules/{sid}/run`: *Send now*. */
  async runSchedule(session: string, id: string): Promise<ScheduledPrompt> {
    const s = normalizeSchedule(
      await this.post<unknown>(`/sessions/${enc(session)}/schedules/${enc(id)}/run`, {}),
    );
    if (!s) throw unreadable();
    return s;
  }

  // ───────────────────────────────────────── ChatGPT (docs/CHATGPT.md)

  /** `GET /api/chatgpt`: found or not, turned on or not, who is signed in,
   * the plan's windows. */
  async getChatGpt(): Promise<ChatGptView> {
    return this.chatGptView(await this.req<unknown>('/chatgpt'));
  }

  /** Desktop: *Use ChatGPT in Mother Claude*, or not. */
  async setChatGpt(enabled: boolean): Promise<ChatGptView> {
    return this.chatGptView(
      await this.req<unknown>('/chatgpt', { method: 'PUT', body: JSON.stringify({ enabled }) }),
    );
  }

  /** Desktop: where conversations without a project work ('': the folder it
   * has unless another is chosen). */
  async setChatGptFolder(folder: string): Promise<ChatGptView> {
    return this.chatGptView(
      await this.req<unknown>('/chatgpt', { method: 'PUT', body: JSON.stringify({ folder }) }),
    );
  }

  /** Desktop: how Claude goes on once ChatGPT's plan is used up. */
  async setChatGptFallback(fallback: ChatGptFallback): Promise<ChatGptView> {
    return this.chatGptView(
      await this.req<unknown>('/chatgpt', { method: 'PUT', body: JSON.stringify({ fallback }) }),
    );
  }

  /** Look for it and read its account now. */
  async refreshChatGpt(): Promise<ChatGptView> {
    return this.chatGptView(await this.post<unknown>('/chatgpt/refresh', {}));
  }

  /** Desktop: open ChatGPT's sign-in page in the default browser. */
  async signInChatGpt(): Promise<void> {
    await this.post<unknown>('/chatgpt/sign-in', {});
  }

  /** Desktop: open the waiting sign-in's page again. */
  async openChatGptSignIn(browser: ChatGptBrowser): Promise<void> {
    await this.post<unknown>('/chatgpt/sign-in/open', { browser });
  }

  async cancelChatGptSignIn(): Promise<void> {
    await this.req<unknown>('/chatgpt/sign-in', { method: 'DELETE' });
  }

  /** The models a ChatGPT conversation can run with. */
  async getChatGptModels(): Promise<ChatGptModel[]> {
    return normalizeChatGptModels(await this.req<unknown>('/chatgpt/models'));
  }

  /** The ChatGPT app's own conversations, the latest first; `after` is a
   * page's `next`. */
  async getChatGptConversations(q = '', after?: string): Promise<ChatGptConversations> {
    return normalizeChatGptConversations(
      await this.req<unknown>(
        `/chatgpt/conversations${query({ q: q.trim() || undefined, after })}`,
      ),
    );
  }

  /** Go on here with one of them: it stays the same conversation, in the
   * ChatGPT app too. `folder`: where it works when its own is not here. */
  bringChatGptConversation(
    id: string,
    body: { access?: ChatGptAccess; folder?: string } = {},
  ): Promise<{ id: string }> {
    return this.post(`/chatgpt/conversations/${enc(id)}/bring`, body);
  }

  /** What a ChatGPT conversation may do (`full`: the dangerous right). */
  async setAccess(id: string, access: ChatGptAccess): Promise<void> {
    await this.post<unknown>(`/sessions/${enc(id)}/access`, { access });
  }

  /** Save a picture of a ChatGPT conversation (`UiEvent.image.ref`) into its
   * project, never over a file: where it is now (`file`: in the project). */
  savePicture(ref: string): Promise<{ path: string; file: string }> {
    return this.post(`${ref.replace(/^\/api(?=\/)/, '')}/save`, {});
  }

  private chatGptView(raw: unknown): ChatGptView {
    const v = normalizeChatGpt(raw);
    if (!v) throw unreadable();
    return v;
  }

  /** *Ask before quitting* (the desktop app's setting, on by default). */
  getQuitSetting(): Promise<QuitView> {
    return this.req<QuitView>('/app/quit');
  }

  /** Desktop: ask before quitting, or not. */
  setQuitSetting(ask: boolean): Promise<QuitView> {
    return this.req<QuitView>('/app/quit', { method: 'PUT', body: JSON.stringify({ ask }) });
  }

  // ─── Moving a session to another computer (docs/PLAN-MACHINES.md §5.8) ──
  // On the computer the session lives on: another computer's client sends
  // them through its proxy (the `move` grant there).

  /** The move sheet's checks, the other computer asked too; nothing is
   * written anywhere. */
  async moveSessionPreflight(id: string, body: SessionMoveBody): Promise<MovePreflight> {
    const p = normalizePreflight(
      await this.post<unknown>(`/sessions/${enc(id)}/move/preflight`, body),
    );
    if (!p) throw unreadable();
    return p;
  }

  /** Starts a move: its record (`202`), then `move` frames. A blocker found
   * again is `409 move_blocked` with the `preflight`. */
  async moveSession(id: string, body: SessionMoveBody): Promise<MoveRecord> {
    return moveOf(await this.post<unknown>(`/sessions/${enc(id)}/move`, body));
  }

  /** The session's computer is offline: it lives on this one (`self`, this
   * computer's id) from now on, from its copy here. */
  takeOverSession(
    id: string,
    self: string,
    opts: { fromCopy?: boolean; folder?: string } = {},
  ): Promise<TakeOverReply & TakeOverFromCopy> {
    return this.post<TakeOverReply & TakeOverFromCopy>(`/sessions/${enc(id)}/move`, {
      to: self,
      takeOver: true,
      ...opts,
    });
  }

  /** Every move this computer keeps (sent and received), newest first. */
  async listMoves(): Promise<MoveRecord[]> {
    return normalizeMoves(await this.req<unknown>('/moves'));
  }

  async getMove(id: string): Promise<MoveRecord> {
    return moveOf(await this.req<unknown>(`/moves/${enc(id)}`));
  }

  /** Until the other computer starts placing it (`409 move_too_late`). */
  async cancelMove(id: string): Promise<MoveRecord> {
    return moveOf(await this.post<unknown>(`/moves/${enc(id)}/cancel`, {}));
  }

  /** Undone on the computer it went to; it lives where it was again. */
  async undoMove(id: string): Promise<MoveRecord> {
    return moveOf(await this.post<unknown>(`/moves/${enc(id)}/undo`, {}));
  }

  /** A move that landed but did not start there starts again. */
  async retryMove(id: string): Promise<MoveRecord> {
    return moveOf(await this.post<unknown>(`/moves/${enc(id)}/retry`, {}));
  }

  /** *Remove the worktree*: the separate folder the move's code landed in,
   * on the computer it went to, once the session left it or ended there
   * (`409 worktree_unsaved` while anything in it is not in a snapshot). */
  async removeMoveWorktree(id: string): Promise<MoveRecord> {
    return moveOf(await this.post<unknown>(`/moves/${enc(id)}/remove-worktree`, {}));
  }

  // ──────────────────────────────────────────────────────────── Transport

  private post<T>(path: string, body: unknown): Promise<T> {
    return this.req<T>(path, { method: 'POST', body: JSON.stringify(body) });
  }

  private async req<T>(
    path: string,
    init: RequestInit & { auth?: boolean; headers?: Record<string, string> } = {},
  ): Promise<T> {
    const { auth, ...rest } = init;
    const res = await this.send(path, rest, { auth: auth !== false });
    const body = await readJson(res);
    const late = lateError(body);
    if (late) throw this.failure(late);
    return body as T;
  }

  /** Perform a request and turn every failure mode into an ApiError. */
  private async send(
    path: string,
    init: RequestInit & { headers?: Record<string, string> },
    opts: { auth?: boolean; accept?: string; allowNotModified?: boolean } = {},
  ): Promise<Response> {
    const cfg = await this.config.ensure();
    const headers = new Headers(init.headers);
    headers.set('Accept', opts.accept ?? 'application/json');
    if (!cfg.desktop) headers.set('ngrok-skip-browser-warning', '1');
    if (opts.auth !== false && cfg.token) headers.set('Authorization', `Bearer ${cfg.token}`);
    if (typeof init.body === 'string') headers.set('Content-Type', 'application/json');

    const url = `${cfg.baseUrl}/api${this.scope}${path}`;
    const mock = activeMock();
    let res: Response;
    try {
      res = mock
        ? await mock.fetch(url, { ...init, headers })
        : await fetch(url, { ...init, headers, cache: 'no-store' });
    } catch (e) {
      throw new ApiError(
        navigator.onLine === false
          ? tr('You are offline.')
          : tr("Can't reach Mother Claude ({error}).", {
              error: e instanceof Error ? e.message : tr('network error'),
            }),
        0,
        'network',
      );
    }

    const type = res.headers.get('content-type') ?? '';
    if (type.includes('text/html')) {
      // A JSON API never answers with a page: a tunnel (e.g. ngrok's free
      // plan) put its browser warning in front of us.
      this.interstitial.set(true);
      throw new ApiError(
        tr(
          'The tunnel is showing its browser warning page. Open this page once in the browser to accept it, then reload.',
        ),
        res.status,
        'interstitial',
      );
    }
    this.interstitial.set(false);

    if (res.status === 304 && opts.allowNotModified) return res;
    if (res.status === 401) {
      // Only the credential in use now counts: an answer to a request sent
      // with a token that was replaced meanwhile (re-pairing) says nothing.
      if (opts.auth !== false && cfg.token === this.config.token()) {
        this.unauthorized();
      }
      const env = parseEnvelope(await res.text().catch(() => ''));
      throw this.failure(
        new ApiError(env.message || tr('Not paired'), 401, 'unauthorized', env.code),
      );
    }
    if (!res.ok) {
      const env = parseEnvelope(await res.text().catch(() => ''));
      // The header, else the body's copy (a proxy may drop the header).
      const header = Number(res.headers.get('retry-after'));
      const retry = Number.isFinite(header) && header > 0 ? header : env.retryAfter;
      throw this.failure(
        new ApiError(
          env.message || `${res.status} ${res.statusText}`.trim(),
          res.status,
          'http',
          env.code,
          retry,
          env.field,
          env.extra,
        ),
      );
    }
    return res;
  }

  /** This client's credential was refused: the device may be unpaired. */
  protected unauthorized(): void {
    this.auth.handleUnauthorized();
  }

  /** The error a refused request rejects with: as the server said it here;
   * another computer's client words some in that computer's name. */
  protected failure(e: ApiError): ApiError {
    return e;
  }
}

export type ApiErrorKind = 'http' | 'network' | 'unauthorized' | 'interstitial' | 'parse';

/** How often a file on its way from another computer is asked for again
 * after it stopped. */
const OPEN_TRIES = 4;

/** Nobody waits for a file any more that was on its way. */
export class NoLongerWanted extends Error {}

/** What kept a file from coming may be over in a moment: this computer or
 * the other one could not be reached. */
function mayPass(e: unknown): boolean {
  if (!(e instanceof ApiError)) return false;
  return e.kind === 'network' || e.status >= 500 || e.code === 'deliverable_elsewhere';
}

export class ApiError extends Error {
  constructor(
    message: string,
    /** HTTP status; 0 for network failures. */
    readonly status: number,
    readonly kind: ApiErrorKind = 'http',
    /** Machine code from the error envelope, e.g. `already_decided`. */
    readonly code?: string,
    /** Seconds, from a 429's Retry-After. */
    readonly retryAfter?: number,
    /** Offending request field, when the server names one. */
    readonly field?: string,
    /** The error object's other fields (e.g. `copy_consent_required`'s
     * `from` and `to`). */
    readonly extra: Readonly<Record<string, unknown>> = {},
  ) {
    super(message);
    this.name = 'ApiError';
  }

  /** A string field of the error object ('' when absent). */
  detail(key: string): string {
    const v = this.extra[key];
    return typeof v === 'string' ? v : '';
  }
}

/** A refusal from (or on the way to) another computer, already worded for
 * the person with that computer's name: `describeError` shows it as it is
 * (docs/PLAN-MACHINES.md §6.2). */
export class MachineApiError extends ApiError {
  constructor(
    cause: ApiError,
    message: string,
    /** The other computer's id. */
    readonly machine: string,
  ) {
    super(
      message,
      cause.status,
      cause.kind,
      cause.code,
      cause.retryAfter,
      cause.field,
      cause.extra,
    );
    this.name = 'MachineApiError';
  }
}

/** A short, human message for any thrown value. */
export function errorMessage(e: unknown): string {
  if (e instanceof ApiError) return e.field ? `${e.message} (${e.field})` : e.message;
  if (e instanceof Error) return e.message;
  return String(e);
}

/** What the UI should say (and offer) for a failure. */
export interface DescribedError {
  text: string;
  /** Offer a Retry button. */
  retry?: boolean;
  /** Seconds before retrying makes sense (429). */
  retryAfter?: number;
  /** The session can't be reached this way: show its caps.limits. */
  noChannel?: boolean;
  /** Someone else already answered (409 already_decided). */
  alreadyDecided?: boolean;
  /** A dangerous action this client may not take. */
  dangerous?: boolean;
  /** Link to the API page (bridge not started). */
  bridge?: boolean;
}

/**
 * The one error → sentence mapper every page uses (design review,
 * "loading/empty/error states"). CLI refusals (422) are shown verbatim.
 */
export function describeError(e: unknown): DescribedError {
  if (!(e instanceof ApiError)) return { text: errorMessage(e) };
  if (e instanceof MachineApiError) {
    return {
      text: e.message,
      ...(e.code === 'machine_unreachable' ? { retry: true } : {}),
      ...(e.code === 'dangerous_blocked' ? { dangerous: true } : {}),
    };
  }
  switch (e.kind) {
    case 'network':
      return {
        text:
          navigator.onLine === false
            ? tr("You're offline.")
            : tr("Can't reach your {computer} (asleep, offline or the tunnel is down).", {
                computer: computerNoun(),
              }),
        retry: true,
      };
    case 'interstitial':
      return {
        text: tr(
          "The tunnel's warning page is in the way: open this page once in the browser, accept it, then reload.",
        ),
      };
    case 'unauthorized':
      return { text: tr('This device is no longer paired.') };
    case 'parse':
      return { text: e.message, retry: true };
    default:
      break;
  }
  const code = e.code ?? '';
  if (e.status === 403 && (code === 'dangerous_blocked' || /dangerous/i.test(e.message))) {
    return {
      text: tr(
        'Only allowed from the {computer}, or allow dangerous actions for this device in Phone & devices.',
        { computer: computerNoun() },
      ),
      dangerous: true,
    };
  }
  if (e.status === 403 && code === 'desktop_only') {
    return { text: tr('Only the desktop app can do this.') };
  }
  if (e.status === 403 && code === 'untrusted_cwd') {
    return {
      text:
        e.message ||
        tr(
          'That folder has never been opened with Claude Code on the {computer}. Open it there once, or start the session from the desktop.',
          { computer: computerNoun() },
        ),
    };
  }
  if (e.status === 400 && code === 'https_required') {
    return {
      text: e.message || tr('Open Mother Claude through the https:// address of your tunnel.'),
    };
  }
  if (e.status === 409 && code === 'switching_account') {
    // Its account changes right now (docs/ACCOUNTS.md §15.1).
    return { text: tr('Switching accounts — try again in a moment.'), retry: true };
  }
  if (e.status === 409 && code === 'session_restarting') {
    // It starts again with other settings right now (a role taken, Bypass
    // permissions made available).
    return { text: tr('Restarting with other settings — try again in a moment.'), retry: true };
  }
  if ((e.status === 409 || e.status === 410) && code === 'already_decided') {
    return { text: e.message || tr('Already answered elsewhere.'), alreadyDecided: true };
  }
  if (e.status === 409 && code === 'no_channel') {
    return { text: e.message || tr("This session can't take that from here."), noChannel: true };
  }
  if (e.status === 422) return { text: e.message };
  if (e.status === 429) {
    const secs = e.retryAfter ?? 30;
    return {
      text: tr('Too many requests. Try again in {n}s.', { n: secs }),
      retry: true,
      retryAfter: secs,
    };
  }
  if (e.status === 503 && code === 'bridge_not_started') {
    return { text: tr('The API is not started. Start it on the API page.'), bridge: true };
  }
  if (e.status === 501) return { text: tr('This server does not support that yet.') };
  if (e.status >= 500) {
    return { text: tr('The server failed: {error}', { error: e.message }), retry: true };
  }
  return { text: errorMessage(e) };
}

function enc(v: string): string {
  return encodeURIComponent(v);
}

/** A diff route's query: `file`, `from`, `max`, else nothing. */
function diffQuery(q: DiffQuery): string {
  const p = new URLSearchParams();
  if (q.file !== undefined) p.set('file', q.file);
  if (q.from) p.set('from', q.from);
  if (q.max !== undefined) p.set('max', String(q.max));
  const s = p.toString();
  return s ? `?${s}` : '';
}

/** `?machine=<id>` for another computer's session, else nothing. */
function machineQuery(machine?: string | null): string {
  return machine ? `?machine=${enc(machine)}` : '';
}

/** An answer that should have been JSON of a known shape, and was not. */
function unreadable(): ApiError {
  return new ApiError(tr('The server sent a response this app could not read.'), 200, 'parse');
}

/** What was read of an extension, or the reason it is nothing. */
function extensionRead(v: unknown): ExtensionRead {
  const r = normalizeExtensionRead(v);
  if (!r) throw unreadable();
  return r;
}

/** A move's record, or the reason it is none. */
function moveOf(v: unknown): MoveRecord {
  const m = normalizeMove(v);
  if (!m) throw unreadable();
  return m;
}

/** `?a=1&b=2` from the defined, non-empty values. */
function query(params: Record<string, string | number | boolean | undefined | null>): string {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== null && v !== '') q.set(k, String(v));
  }
  const s = q.toString();
  return s ? `?${s}` : '';
}

/** The error in an answer that took its time: it had begun as a success by
 * then (`server/late.rs`). */
function lateError(body: unknown): ApiError | null {
  const late = (body as { lateError?: { status?: unknown; error?: unknown } } | null)?.lateError;
  if (!late || typeof late !== 'object') return null;
  const env = parseEnvelope(JSON.stringify({ error: late.error }));
  const status = typeof late.status === 'number' ? late.status : 500;
  const { message, code, retryAfter, field, extra } = env;
  return new ApiError(message || `${status}`, status, 'http', code, retryAfter, field, extra);
}

async function readJson(res: Response): Promise<unknown> {
  if (res.status === 204) return null;
  const text = await res.text();
  if (!text.trim()) return null;
  try {
    return JSON.parse(text);
  } catch {
    throw new ApiError(
      tr('The server sent a response this app could not read.'),
      res.status,
      'parse',
    );
  }
}

/** `{"error":{"code","message","field", …}}`, `{"error":"…"}`, `{"message":"…"}` or text. */
function parseEnvelope(text: string): {
  code?: string;
  message?: string;
  field?: string;
  retryAfter?: number;
  extra?: Record<string, unknown>;
} {
  const trimmed = text.trim();
  if (!trimmed) return {};
  try {
    const body = JSON.parse(trimmed) as {
      error?: string | { code?: string; message?: string; field?: string; retryAfter?: unknown };
      message?: string;
      code?: string;
    };
    if (typeof body.error === 'string') return { message: body.error, code: body.code };
    if (body.error && typeof body.error === 'object') {
      const {
        code,
        message,
        field,
        retryAfter: retry,
        ...extra
      } = body.error as Record<string, unknown>;
      return {
        code: typeof code === 'string' ? code : undefined,
        message: typeof message === 'string' ? message : undefined,
        field: typeof field === 'string' ? field : undefined,
        ...(typeof retry === 'number' && Number.isFinite(retry) && retry > 0
          ? { retryAfter: retry }
          : {}),
        extra,
      };
    }
    if (typeof body.message === 'string') return { message: body.message, code: body.code };
  } catch {
    /* plain text */
  }
  return { message: trimmed.slice(0, 300) };
}
