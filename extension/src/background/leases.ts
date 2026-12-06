// Leases: one Claude Code session's right to act in this browser, shown as
// tab groups (colored, titled after the session): one in each window the
// session works in, private (incognito, InPrivate) windows too. A session
// acts only in its groups' tabs; a tab the user drags into a group joins the
// lease, one dragged out leaves it. A tab never moves between windows: one
// that joins the lease from another window gets a group of its own there.
//
// Chrome has no empty tab groups, so a new lease's group holds a small
// placeholder page until the session opens its first tab, which reuses it.
// Only in a normal window: a private window cannot show the extension's own
// pages, so a lease opened for one makes its group with its first page.

import { CommandError } from '../shared/errors.ts';
import type { LeaseInfo, LeaseOpenFrame, TabGroupColor } from '../shared/protocol.ts';
import { TAB_GROUP_COLORS } from '../shared/protocol.ts';
import { defaultPrivate, groupFor, removalIsStop } from '../shared/windows.ts';
import { privateAllowed } from './env.ts';
import type { LeaseGroup, LeaseRecord, Store } from './state.ts';

export const STOP_HOLD_MS = 60_000;
const TITLE_MAX = 40;
/** How long a removed group waits to learn whether its window closed. */
const WINDOW_CLOSE_GRACE_MS = 400;
/** How long a closing window is remembered. */
const CLOSING_WINDOW_MS = 10_000;

export function placeholderUrl(lease: string): string {
  return chrome.runtime.getURL(`lease.html#${encodeURIComponent(lease)}`);
}

export function isPlaceholderUrl(url: string | undefined): boolean {
  return !!url && url.startsWith(chrome.runtime.getURL('lease.html'));
}

function validColor(c: string | undefined): TabGroupColor | null {
  return c && (TAB_GROUP_COLORS as readonly string[]).includes(c) ? (c as TabGroupColor) : null;
}

/** A stable color for a lease the desktop gave none (never grey: that reads as "off"). */
export function colorFor(lease: string): TabGroupColor {
  let h = 0;
  for (const ch of lease) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  const palette = TAB_GROUP_COLORS.filter((c) => c !== 'grey');
  return palette[h % palette.length] ?? 'blue';
}

export function groupTitle(rec: LeaseRecord): string {
  const t = rec.session.title.trim() || 'Claude Code';
  return t.length > TITLE_MAX ? `${t.slice(0, TITLE_MAX - 1)}…` : t;
}

async function groupExists(groupId: number): Promise<boolean> {
  try {
    await chrome.tabGroups.get(groupId);
    return true;
  } catch {
    return false;
  }
}

function privateRefused(): CommandError {
  return new CommandError(
    'private_not_allowed',
    'the extension is not allowed in private windows: the user can turn on "Allow in Incognito" (Chrome) or "Allow in InPrivate" (Edge) for it',
  );
}

export interface LeaseHooks {
  /** The user stopped a lease (Stop, or closed its last group). */
  revoked(rec: LeaseRecord): void;
  changed(): void;
}

export class Leases {
  private readonly store: Store;
  private readonly hooks: LeaseHooks;
  /** Groups we remove ourselves: not a user's revoke. */
  private readonly expectRemoval = new Set<number>();
  /** Which lease each known tab belongs to (onRemoved no longer says). */
  private readonly tabLease = new Map<number, string>();
  private readonly opening = new Map<string, Promise<number | null>>();
  private readonly recentlyLeft = new Map<number, { lease: string; at: number }>();
  /** Windows closing now: their groups go with them, which is not a Stop. */
  private readonly closingWindows = new Map<number, number>();

  constructor(store: Store, hooks: LeaseHooks) {
    this.store = store;
    this.hooks = hooks;
  }

  get(lease: string): LeaseRecord | undefined {
    return this.store.session.leases[lease];
  }

  all(): LeaseRecord[] {
    return Object.values(this.store.session.leases);
  }

  /** One of the lease's groups. */
  hasGroup(rec: LeaseRecord, groupId: number | undefined): boolean {
    return groupId !== undefined && groupId >= 0 && rec.groups.some((g) => g.groupId === groupId);
  }

  byGroup(groupId: number): LeaseRecord | undefined {
    if (groupId < 0) return undefined;
    return this.all().find((l) => this.hasGroup(l, groupId));
  }

  /** The lease of a tab as last seen (works after the tab is gone). */
  leaseOfTab(tabId: number): LeaseRecord | undefined {
    const lease = this.tabLease.get(tabId);
    return lease ? this.get(lease) : undefined;
  }

  noteTab(tabId: number, groupId: number | undefined): void {
    const rec = groupId === undefined ? undefined : this.byGroup(groupId);
    if (rec) {
      this.tabLease.set(tabId, rec.lease);
      this.recentlyLeft.delete(tabId);
      return;
    }
    const before = this.tabLease.get(tabId);
    this.tabLease.delete(tabId);
    if (before) this.recentlyLeft.set(tabId, { lease: before, at: Date.now() });
  }

  /**
   * The lease of a tab that just closed. Chrome reports a closing grouped tab
   * as leaving its group first, so a tab that left a moment ago still counts.
   */
  leaseOfClosedTab(tabId: number): LeaseRecord | undefined {
    const now = this.leaseOfTab(tabId);
    if (now) return now;
    const left = this.recentlyLeft.get(tabId);
    this.recentlyLeft.delete(tabId);
    return left && Date.now() - left.at < 2000 ? this.get(left.lease) : undefined;
  }

  forgetTab(tabId: number): void {
    this.tabLease.delete(tabId);
    for (const rec of this.all()) {
      if (rec.placeholderTabId === tabId) rec.placeholderTabId = null;
      if (rec.activeTabId === tabId) rec.activeTabId = null;
    }
    this.store.persist();
  }

  /** A window is closing (a tab said `isWindowClosing`) or closed. */
  noteWindowClosing(windowId: number): void {
    const now = Date.now();
    for (const [id, at] of this.closingWindows) {
      if (now - at > CLOSING_WINDOW_MS) this.closingWindows.delete(id);
    }
    this.closingWindows.set(windowId, now);
  }

  /** Whether a removed group went with its window. */
  private async windowClosed(windowId: number | undefined): Promise<boolean> {
    if (windowId === undefined || windowId < 0) return false;
    await new Promise((r) => setTimeout(r, WINDOW_CLOSE_GRACE_MS));
    const at = this.closingWindows.get(windowId);
    if (at !== undefined && Date.now() - at < CLOSING_WINDOW_MS) return true;
    try {
      await chrome.windows.get(windowId);
      return false;
    } catch {
      return true;
    }
  }

  isStopped(rec: LeaseRecord): boolean {
    return rec.stoppedUntil > Date.now();
  }

  async tabsOf(rec: LeaseRecord): Promise<chrome.tabs.Tab[]> {
    const out: chrome.tabs.Tab[] = [];
    for (const g of rec.groups) {
      try {
        const tabs = await chrome.tabs.query({ groupId: g.groupId });
        for (const t of tabs) if (t.id !== undefined) this.tabLease.set(t.id, rec.lease);
        out.push(...tabs);
      } catch {
        // the group is gone
      }
    }
    return out.sort((a, b) => a.windowId - b.windowId || a.index - b.index);
  }

  /** The lease's tabs with a page (not the placeholder). */
  async pageTabs(rec: LeaseRecord): Promise<chrome.tabs.Tab[]> {
    const tabs = await this.tabsOf(rec);
    return tabs.filter(
      (t) => !(t.id === rec.placeholderTabId && isPlaceholderUrl(t.url ?? t.pendingUrl)),
    );
  }

  async contains(rec: LeaseRecord, tabId: number): Promise<boolean> {
    try {
      const tab = await chrome.tabs.get(tabId);
      return this.hasGroup(rec, tab.groupId);
    } catch {
      return false;
    }
  }

  /**
   * Where commands without a tabId run: the one the session chose, else the
   * one the user looked at last (each window has an active tab of its own).
   */
  async activeTab(rec: LeaseRecord): Promise<number | null> {
    const tabs = await this.pageTabs(rec);
    if (rec.activeTabId !== null && tabs.some((t) => t.id === rec.activeTabId))
      return rec.activeTabId;
    const actives = tabs.filter((t) => t.active);
    const pool = actives.length ? actives : tabs;
    const pick = [...pool].sort((a, b) => (b.lastAccessed ?? 0) - (a.lastAccessed ?? 0))[0];
    rec.activeTabId = pick?.id ?? null;
    this.store.persist();
    return rec.activeTabId;
  }

  /** A command for a lease whose group is still being made waits for it. */
  async whenReady(lease: string): Promise<void> {
    await this.opening.get(lease)?.catch(() => undefined);
  }

  /** `lease.open`: the lease's first group (none yet for a private window). */
  async open(frame: LeaseOpenFrame): Promise<number | null> {
    const work = this.doOpen(frame);
    this.opening.set(frame.lease, work);
    try {
      return await work;
    } finally {
      if (this.opening.get(frame.lease) === work) this.opening.delete(frame.lease);
    }
  }

  private async doOpen(frame: LeaseOpenFrame): Promise<number | null> {
    if (frame.private && !(await privateAllowed())) throw privateRefused();
    const existing = this.get(frame.lease);
    if (existing) {
      existing.session = frame.session;
      const color = validColor(frame.color);
      if (color) existing.color = color;
      existing.stoppedUntil = 0;
      await this.prune(existing);
      if (existing.groups.length) {
        for (const g of existing.groups) {
          await chrome.tabGroups
            .update(g.groupId, { title: groupTitle(existing), color: existing.color })
            .catch(() => undefined);
        }
        this.store.persist();
        this.hooks.changed();
        return existing.groups[0]?.groupId ?? null;
      }
      if (frame.private) {
        existing.startsPrivate = true;
        this.store.persist();
        this.hooks.changed();
        return null;
      }
      const { groupId } = await this.createGroup(existing, { private: false });
      this.hooks.changed();
      return groupId;
    }
    const rec: LeaseRecord = {
      lease: frame.lease,
      session: frame.session,
      color: validColor(frame.color) ?? colorFor(frame.lease),
      groups: [],
      placeholderTabId: null,
      activeTabId: null,
      stoppedUntil: 0,
      openedAt: Date.now(),
    };
    this.store.session.leases[rec.lease] = rec;
    if (frame.private) {
      // Its first page makes its group, in a private window.
      rec.startsPrivate = true;
      await this.store.flush();
      this.hooks.changed();
      return null;
    }
    const { groupId } = await this.createGroup(rec, { private: false });
    await this.store.flush();
    this.hooks.changed();
    return groupId;
  }

  /** Forget the groups that are gone. */
  private async prune(rec: LeaseRecord): Promise<void> {
    const kept: LeaseGroup[] = [];
    for (const g of rec.groups) if (await groupExists(g.groupId)) kept.push(g);
    if (kept.length !== rec.groups.length) {
      rec.groups = kept;
      this.store.persist();
    }
  }

  /** A window of the wanted kind: `near` if it is one, else the last focused, else any, else a new one. */
  private async pickWindow(wantPrivate: boolean, near?: number): Promise<number> {
    if (wantPrivate && !(await privateAllowed())) throw privateRefused();
    const fits = (w: chrome.windows.Window | null | undefined): w is chrome.windows.Window =>
      !!w && w.id !== undefined && w.type === 'normal' && !!w.incognito === wantPrivate;
    if (near !== undefined) {
      const w = await chrome.windows.get(near).catch(() => null);
      if (fits(w) && w.id !== undefined) return w.id;
    }
    const focused = await chrome.windows
      .getLastFocused({ windowTypes: ['normal'] })
      .catch(() => null);
    if (fits(focused) && focused.id !== undefined) return focused.id;
    const all = await chrome.windows.getAll({ windowTypes: ['normal'] });
    const pick = all.find(fits);
    if (pick?.id !== undefined) return pick.id;
    const created = await chrome.windows.create({
      focused: false,
      type: 'normal',
      ...(wantPrivate ? { incognito: true } : {}),
    });
    if (created?.id === undefined) throw new Error('cannot open a window');
    return created.id;
  }

  /**
   * A new group for the lease, holding a first page or (in a normal window)
   * the placeholder.
   */
  private async createGroup(
    rec: LeaseRecord,
    opts: { private: boolean; first?: { url: string; active: boolean }; near?: number },
  ): Promise<{ groupId: number; tabId: number }> {
    const windowId = await this.pickWindow(opts.private, opts.near);
    const first = opts.first;
    const tab = await chrome.tabs.create({
      windowId,
      url: first?.url ?? placeholderUrl(rec.lease),
      active: first?.active ?? false,
    });
    if (tab.id === undefined) throw new Error('the tab has no id');
    const groupId = await chrome.tabs.group({ tabIds: [tab.id], createProperties: { windowId } });
    await chrome.tabGroups.update(groupId, {
      title: groupTitle(rec),
      color: rec.color,
      collapsed: false,
    });
    rec.groups.push({ groupId, private: opts.private });
    if (first) rec.activeTabId = tab.id;
    else rec.placeholderTabId = tab.id;
    this.tabLease.set(tab.id, rec.lease);
    this.store.persist();
    return { groupId, tabId: tab.id };
  }

  /** The kind of window a new tab goes into when the session did not say. */
  private async activePrivate(rec: LeaseRecord): Promise<boolean> {
    let active: boolean | undefined;
    if (rec.activeTabId !== null) {
      const t = await chrome.tabs.get(rec.activeTabId).catch(() => null);
      if (t && this.hasGroup(rec, t.groupId)) active = !!t.incognito;
    }
    return defaultPrivate(active, rec.groups, rec.startsPrivate);
  }

  /** The placeholder goes once the lease has a page elsewhere (its group with it, quietly). */
  private async dropPlaceholder(rec: LeaseRecord, keep?: number): Promise<void> {
    const id = rec.placeholderTabId;
    if (id === null || id === keep) return;
    rec.placeholderTabId = null;
    try {
      const ph = await chrome.tabs.get(id);
      if (!isPlaceholderUrl(ph.url ?? ph.pendingUrl)) return;
      if (ph.groupId >= 0) {
        const mates = await chrome.tabs.query({ groupId: ph.groupId });
        if (mates.length <= 1) this.expectRemoval.add(ph.groupId);
      }
      await chrome.tabs.remove(id);
    } catch {
      // already gone
    }
  }

  /**
   * Open a page in the lease: in a private window or a normal one as asked
   * (else as `near`, the tab a link was clicked in, else as the lease's
   * active tab), in the lease's group there — reusing the placeholder —
   * or a new group.
   */
  async openTab(
    rec: LeaseRecord,
    url: string,
    active: boolean,
    opts: { private?: boolean; near?: chrome.tabs.Tab } = {},
  ): Promise<chrome.tabs.Tab> {
    const wantPrivate = opts.near
      ? !!opts.near.incognito
      : (opts.private ?? (await this.activePrivate(rec)));
    if (wantPrivate && !(await privateAllowed())) throw privateRefused();
    await this.prune(rec);
    // A normal page takes the placeholder (in the opener's window, if any).
    if (!wantPrivate && rec.placeholderTabId !== null) {
      const id = rec.placeholderTabId;
      const ph = await chrome.tabs.get(id).catch(() => null);
      if (
        ph &&
        this.hasGroup(rec, ph.groupId) &&
        (!opts.near || ph.windowId === opts.near.windowId)
      ) {
        rec.placeholderTabId = null;
        const tab = await chrome.tabs.update(id, { url, active });
        rec.activeTabId = id;
        this.store.persist();
        if (tab) return tab;
      }
    }
    let activeGroup: number | undefined;
    if (rec.activeTabId !== null) {
      activeGroup = (await chrome.tabs.get(rec.activeTabId).catch(() => null))?.groupId;
    }
    const group = groupFor(rec.groups, wantPrivate, [opts.near?.groupId, activeGroup]);
    let tab: chrome.tabs.Tab;
    if (group) {
      const tabs = await chrome.tabs.query({ groupId: group.groupId });
      const last = tabs.sort((a, b) => a.index - b.index)[tabs.length - 1];
      tab = await chrome.tabs.create({
        url,
        active,
        ...(last ? { windowId: last.windowId, index: last.index + 1 } : {}),
      });
      if (tab.id === undefined) throw new Error('the tab has no id');
      await chrome.tabs.group({ groupId: group.groupId, tabIds: [tab.id] });
      this.tabLease.set(tab.id, rec.lease);
      rec.activeTabId = tab.id;
      this.store.persist();
    } else {
      const made = await this.createGroup(rec, {
        private: wantPrivate,
        first: { url, active },
        near: opts.near?.windowId,
      });
      this.hooks.changed();
      tab = await chrome.tabs.get(made.tabId);
    }
    await this.dropPlaceholder(rec, tab.id);
    return tab;
  }

  /**
   * Put a tab into the lease: its group in the tab's own window, or a new
   * group made around it there. Never moves the tab.
   */
  private async join(rec: LeaseRecord, tab: chrome.tabs.Tab): Promise<void> {
    if (tab.id === undefined) throw new Error('the tab has no id');
    if (this.hasGroup(rec, tab.groupId)) {
      this.tabLease.set(tab.id, rec.lease);
      return;
    }
    if (tab.incognito && !(await privateAllowed())) throw privateRefused();
    await this.prune(rec);
    for (const g of rec.groups) {
      const info = await chrome.tabGroups.get(g.groupId).catch(() => null);
      if (info?.windowId === tab.windowId) {
        await chrome.tabs.group({ groupId: g.groupId, tabIds: [tab.id] });
        this.tabLease.set(tab.id, rec.lease);
        return;
      }
    }
    const groupId = await chrome.tabs.group({
      tabIds: [tab.id],
      createProperties: { windowId: tab.windowId },
    });
    await chrome.tabGroups.update(groupId, {
      title: groupTitle(rec),
      color: rec.color,
      collapsed: false,
    });
    rec.groups.push({ groupId, private: !!tab.incognito });
    this.tabLease.set(tab.id, rec.lease);
  }

  /**
   * The user's own tab joins the lease (the side panel's Connect), in its
   * own window, and becomes the lease's active tab. The placeholder page
   * goes if nothing used it yet.
   */
  async adopt(rec: LeaseRecord, tabId: number): Promise<void> {
    const other = this.leaseOfTab(tabId);
    if (other && other.lease !== rec.lease) {
      throw new Error('this tab already works for another session (Stop it there first)');
    }
    const tab = await chrome.tabs.get(tabId);
    await this.join(rec, tab);
    rec.activeTabId = tabId;
    await this.dropPlaceholder(rec, tabId);
    this.store.persist();
    this.hooks.changed();
  }

  /** The side panel's "add this tab": it joins the lease in its own window. */
  async addTab(rec: LeaseRecord, tabId: number): Promise<void> {
    const other = this.leaseOfTab(tabId);
    if (other && other.lease !== rec.lease) {
      throw new Error('this tab already works for another session (Stop it there first)');
    }
    await this.join(rec, await chrome.tabs.get(tabId));
    this.store.persist();
    this.hooks.changed();
  }

  /** The command closes a tab; when it was its group's last one the group goes too, quietly. */
  async closeTab(rec: LeaseRecord, tabId: number): Promise<void> {
    const tab = await chrome.tabs.get(tabId).catch(() => null);
    if (tab && this.hasGroup(rec, tab.groupId)) {
      const mates = await chrome.tabs.query({ groupId: tab.groupId });
      if (mates.length <= 1) this.expectRemoval.add(tab.groupId);
    }
    await chrome.tabs.remove(tabId);
  }

  /** End a lease: ungroup (or close) its tabs. Detaching the debugger is the caller's. */
  async close(lease: string, closeTabs: boolean): Promise<number[]> {
    const rec = this.get(lease);
    if (!rec) return [];
    const tabs = await this.tabsOf(rec);
    delete this.store.session.leases[lease];
    void this.store.flush();
    for (const g of rec.groups) this.expectRemoval.add(g.groupId);
    const ids = tabs.map((t) => t.id).filter((id): id is number => id !== undefined);
    for (const id of ids) this.tabLease.delete(id);
    const placeholder = rec.placeholderTabId;
    try {
      if (closeTabs) {
        if (ids.length) await chrome.tabs.remove(ids);
      } else {
        const [first, ...rest] = ids.filter((id) => id !== placeholder);
        if (first !== undefined) await chrome.tabs.ungroup([first, ...rest]);
        if (placeholder !== null && ids.includes(placeholder))
          await chrome.tabs.remove(placeholder);
      }
    } catch {
      // tabs already gone
    }
    this.hooks.changed();
    return ids;
  }

  /** Stop pressed: refuse the lease's commands for a minute (or until resumed). */
  revoke(lease: string): LeaseRecord | undefined {
    const rec = this.get(lease);
    if (!rec) return undefined;
    rec.stoppedUntil = Date.now() + STOP_HOLD_MS;
    // Written at once, not coalesced: a Stop must survive a worker restart.
    void this.store.flush();
    this.hooks.revoked(rec);
    this.hooks.changed();
    return rec;
  }

  /** Lift a Stop; resolves once that is saved (before the desktop hears of it). */
  async resume(lease: string): Promise<LeaseRecord | undefined> {
    const rec = this.get(lease);
    if (!rec) return undefined;
    rec.stoppedUntil = 0;
    await this.store.flush();
    this.hooks.changed();
    return rec;
  }

  /**
   * A group disappeared. The lease's last one, removed by the user (its tabs
   * closed, ungrouped): a Stop. One that went with its window (a private
   * window closed, say), one we removed ourselves, or one of several: only
   * those tabs leave the lease.
   */
  async onGroupRemoved(group: { id: number; windowId?: number }): Promise<void> {
    const rec = this.byGroup(group.id);
    if (!rec) {
      this.expectRemoval.delete(group.id);
      return;
    }
    rec.groups = rec.groups.filter((g) => g.groupId !== group.id);
    if (!rec.groups.length) {
      rec.placeholderTabId = null;
      rec.activeTabId = null;
    }
    this.store.persist();
    const expected = this.expectRemoval.delete(group.id);
    const windowClosed = expected ? false : await this.windowClosed(group.windowId);
    const stop = removalIsStop({ expected, windowClosed, groupsLeft: rec.groups.length });
    if (!stop || this.get(rec.lease) !== rec) {
      this.hooks.changed();
      return;
    }
    this.revoke(rec.lease);
  }

  onTabActivated(tabId: number): void {
    const rec = this.leaseOfTab(tabId);
    if (rec && rec.placeholderTabId !== tabId) {
      rec.activeTabId = tabId;
      this.store.persist();
    }
  }

  /** After a restart: keep the groups that still exist, else find them by their title. */
  async verify(): Promise<void> {
    for (const rec of this.all()) {
      await this.prune(rec);
      if (!rec.groups.length) rec.groups = await this.findGroups(rec);
      if (rec.groups.length) await this.tabsOf(rec);
    }
    this.store.persist();
  }

  /** The groups with the lease's title and color no other lease has, each with its kind of window. */
  private async findGroups(rec: LeaseRecord): Promise<LeaseGroup[]> {
    try {
      const groups = await chrome.tabGroups.query({ title: groupTitle(rec), color: rec.color });
      const taken = new Set(
        this.all()
          .filter((l) => l !== rec)
          .flatMap((l) => l.groups.map((g) => g.groupId)),
      );
      const out: LeaseGroup[] = [];
      for (const g of groups) {
        if (taken.has(g.id)) continue;
        const w = await chrome.windows.get(g.windowId).catch(() => null);
        out.push({ groupId: g.id, private: !!w?.incognito });
      }
      return out;
    } catch {
      return [];
    }
  }

  /** The desktop's list is the truth: adopt what it has, release what it dropped. */
  async reconcile(list: LeaseInfo[]): Promise<void> {
    const wanted = new Map(list.map((l) => [l.lease, l]));
    for (const rec of this.all()) {
      if (!wanted.has(rec.lease)) await this.close(rec.lease, false);
    }
    for (const info of list) {
      let rec = this.get(info.lease);
      if (!rec) {
        rec = {
          lease: info.lease,
          session: info.session ?? { id: '', title: '' },
          color: validColor(info.color) ?? colorFor(info.lease),
          groups: [],
          placeholderTabId: null,
          activeTabId: null,
          stoppedUntil: 0,
          openedAt: Date.now(),
        };
        this.store.session.leases[rec.lease] = rec;
      } else {
        const color = validColor(info.color);
        const changed =
          (info.session && info.session.title !== rec.session.title) ||
          (color && color !== rec.color);
        if (info.session) rec.session = info.session;
        if (color) rec.color = color;
        if (changed) {
          for (const g of rec.groups) {
            await chrome.tabGroups
              .update(g.groupId, { title: groupTitle(rec), color: rec.color })
              .catch(() => undefined);
          }
        }
      }
      await this.prune(rec);
      if (!rec.groups.length) {
        // Group ids are not stable across browser restarts: never adopt the
        // desktop's remembered id, only groups with this lease's title and color.
        rec.groups = await this.findGroups(rec);
        if (rec.groups.length) await this.tabsOf(rec);
      }
    }
    this.store.persist();
    this.hooks.changed();
  }
}
