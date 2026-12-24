import { Injectable, inject, signal } from '@angular/core';

import { ApiService } from './api.service';
import { RealtimeService } from './realtime.service';
import { AllResources, ComputerResources } from './resources';

/** While a screen shows it, it is asked again this often. */
const ASK_AGAIN_MS = 20_000;

/**
 * What each of the user's computers has (`GET /api/machines/resources`): read
 * while a screen shows it, again every twenty seconds and when a computer
 * says that something came or went (`{t:'machines', what:'resources'}`).
 */
@Injectable({ providedIn: 'root' })
export class ResourcesService {
  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);

  readonly view = signal<AllResources | null>(null);

  private watchers = 0;
  private timer?: ReturnType<typeof setInterval>;
  private loading: Promise<void> | null = null;

  constructor() {
    this.realtime.machines$.subscribe((f) => {
      if (this.watchers && f.what === 'resources') void this.load();
    });
    this.realtime.refetch$.subscribe(() => {
      if (this.watchers) void this.load();
    });
  }

  /** A screen shows it: returns its release. */
  watch(): () => void {
    this.watchers += 1;
    if (this.watchers === 1) {
      void this.load();
      this.timer = setInterval(() => {
        if (typeof document === 'undefined' || !document.hidden) void this.load();
      }, ASK_AGAIN_MS);
    }
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.watchers -= 1;
      if (!this.watchers) clearInterval(this.timer);
    };
  }

  /** Read it now, one request at a time; what is known stays when it fails. */
  load(): Promise<void> {
    this.loading ??= this.api
      .getResources()
      .then((v) => this.view.set(v))
      .catch(() => undefined)
      .finally(() => (this.loading = null));
    return this.loading;
  }

  /** A paired computer's, or this one's (no id). */
  of(machine?: string): ComputerResources | undefined {
    const v = this.view();
    return machine ? v?.machines.find((m) => m.machine === machine) : v?.here;
  }
}
