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
 * Where only that matters (whether ChatGPT is there), it is read once and
 * then when that is said ({@link follow}).
 */
@Injectable({ providedIn: 'root' })
export class ResourcesService {
  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);

  readonly view = signal<AllResources | null>(null);

  private watchers = 0;
  /** Read once; it follows what is said from then on. */
  private following = false;
  private timer?: ReturnType<typeof setInterval>;
  private loading: Promise<void> | null = null;

  constructor() {
    this.realtime.machines$.subscribe((f) => {
      if (this.wanted() && (f.what === 'resources' || f.what === 'peers')) void this.load();
    });
    this.realtime.refetch$.subscribe(() => {
      if (this.wanted()) void this.load();
    });
  }

  private wanted(): boolean {
    return this.following || this.watchers > 0;
  }

  /** Read it once, and again when a computer says something came or went. */
  follow(): void {
    if (this.following) return;
    this.following = true;
    if (!this.view()) void this.load();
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
