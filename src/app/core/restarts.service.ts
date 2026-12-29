import { DestroyRef, Injectable, inject, signal } from '@angular/core';

import { ApiService } from './api.service';
import { AuthService } from './auth.service';
import { tr } from './i18n/i18n';
import { MachineScopes } from './machine-scope';
import type { ContinueBody, PermissionMode, SessionSummary } from './models';
import { NoticeService } from './notice.service';
import { pinKey } from './pins';
import { RealtimeService } from './realtime.service';
import { RestartsView } from './restarts';
import { SessionActionsService } from './session-actions.service';
import { runsUnapproved } from './session-talk';

/** A session of the *Stopped by a restart* group, and the other computer
 * it is on (null: this one). */
export interface RestartedSession {
  session: SessionSummary;
  machine: string | null;
}

/**
 * Sessions a restart stopped (`core/restarts.ts`): continue one as it ran,
 * dismiss one or all — here, or on another computer through its scope — and
 * this computer's setting of how long they stay (Settings › Session list).
 * A dismissed session leaves the group once its computer's next list says
 * so (at once: the server takes the mark off its summary).
 */
@Injectable({ providedIn: 'root' })
export class RestartsService {
  private api = inject(ApiService);
  private auth = inject(AuthService);
  private scopes = inject(MachineScopes);
  private actions = inject(SessionActionsService);
  private notices = inject(NoticeService);

  /** This computer's setting and count (null until read). */
  readonly view = signal<RestartsView | null>(null);
  /** Cards with a dismiss in flight (`pinKey`). */
  readonly busy = signal<ReadonlySet<string>>(new Set());

  constructor() {
    const sub = inject(RealtimeService).restarts$.subscribe(() => {
      if (this.view()) void this.load().catch(() => undefined);
    });
    inject(DestroyRef).onDestroy(() => sub.unsubscribe());
  }

  /** Read this computer's setting (the Settings page). */
  async load(): Promise<RestartsView> {
    const v = await this.api.getRestarts();
    this.view.set(v);
    return v;
  }

  /** Keep them `days` days; null: until continued or dismissed. */
  async setKeepDays(days: number | null): Promise<RestartsView> {
    const v = await this.api.setRestartsKeepDays(days);
    this.view.set(v);
    return v;
  }

  /** Continue it as it ran (its model, effort and permission mode) and
   * open it. A mode without permission prompts goes along only where this
   * device may start one; else it continues in the default mode. */
  async continueSession(s: SessionSummary, machine: string | null): Promise<void> {
    const r = s.restart;
    const actions = machine ? this.scopes.get(machine, SessionActionsService) : this.actions;
    const may =
      this.auth.canDangerous() && (!machine || this.scopes.context(machine).mayDangerous());
    const mode = r?.permissionMode;
    // (A role of a team goes on as its team has it.)
    const body: ContinueBody = s.role
      ? {}
      : {
          ...(r?.model ? { model: r.model } : {}),
          ...(r?.effort ? { effort: r.effort } : {}),
          ...(mode && (may || !runsUnapproved(mode))
            ? { permissionMode: mode as PermissionMode }
            : {}),
        };
    await actions.continueHere(s, body);
  }

  /** It leaves the group, here or on its computer. */
  async dismiss(s: SessionSummary, machine: string | null): Promise<void> {
    const key = pinKey(s.id, machine);
    if (this.busy().has(key)) return;
    this.setBusy([key], true);
    try {
      await (machine ? this.scopes.api(machine) : this.api).dismissRestart(s.id);
    } catch (e) {
      this.notices.error(e, () => void this.dismiss(s, machine), tr('Could not dismiss it'));
    } finally {
      this.setBusy([key], false);
    }
  }

  /** Every one shown leaves the group: this computer's all at once when
   * `allHere` (none is hidden by a filter), else one by one; another
   * computer's one by one through its scope. */
  async dismissAll(list: RestartedSession[], allHere: boolean): Promise<void> {
    const keys = list.map((x) => pinKey(x.session.id, x.machine));
    this.setBusy(keys, true);
    try {
      const here = list.filter((x) => !x.machine);
      const elsewhere = list.filter((x) => x.machine);
      const asks: Promise<unknown>[] = elsewhere.map((x) =>
        this.scopes.api(x.machine as string).dismissRestart(x.session.id),
      );
      if (here.length && allHere) asks.push(this.api.dismissAllRestarts());
      else asks.push(...here.map((x) => this.api.dismissRestart(x.session.id)));
      const results = await Promise.allSettled(asks);
      const failed = results.find((r): r is PromiseRejectedResult => r.status === 'rejected');
      if (failed) this.notices.error(failed.reason, undefined, tr('Could not dismiss them all'));
    } finally {
      this.setBusy(keys, false);
    }
  }

  private setBusy(keys: string[], on: boolean): void {
    this.busy.update((prev) => {
      const next = new Set(prev);
      for (const k of keys) {
        if (on) next.add(k);
        else next.delete(k);
      }
      return next;
    });
  }
}
