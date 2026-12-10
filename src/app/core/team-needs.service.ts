import { Injectable, computed, inject, signal } from '@angular/core';

import { ApiService, describeError } from './api.service';
import { RealtimeService } from './realtime.service';
import { TeamNeedOf, needsInOrder, withTeamNeeds } from './teams';

/**
 * What every running team waits for from you (docs/TEAMS.md "What needs
 * you"), for the menu's Teams badge and the Teams page. Once started (the
 * shell, when this device is paired) it reads `GET /api/teams/needs`; then
 * a team's view on a `{t:"teams"}` frame replaces that team's needs (the
 * server sends the view again after each change to its board), a removed
 * team takes its own away, and a refetch (a reconnect) reads them again.
 */
@Injectable({ providedIn: 'root' })
export class TeamNeedsService {
  private readonly api = inject(ApiService);
  private readonly realtime = inject(RealtimeService);

  /** Every running team's needs, oldest first. */
  readonly needs = signal<TeamNeedOf[]>([]);
  readonly count = computed(() => this.needs().length);
  /** Why the last read failed ('' when it worked). */
  readonly error = signal('');

  private started = false;
  private loading: Promise<void> | null = null;
  private again = false;

  constructor() {
    this.realtime.teams$.subscribe((f) => {
      if (!this.started) return;
      if (f.team) {
        const team = f.team;
        this.needs.update((all) => withTeamNeeds(all, team));
      }
      if (f.removed) {
        const gone = f.removed;
        this.needs.update((all) => all.filter((n) => n.team !== gone));
      }
    });
    this.realtime.refetch$.subscribe(() => {
      if (this.started) void this.load();
    });
  }

  /** Follow them from now on (once; later calls do nothing). */
  start(): void {
    if (this.started) return;
    this.started = true;
    void this.load();
  }

  /** `GET /api/teams/needs`, one at a time (a request meanwhile reads
   * again once it is back). */
  load(): Promise<void> {
    if (this.loading) {
      this.again = true;
      return this.loading;
    }
    this.loading = this.fetch().finally(() => {
      this.loading = null;
      if (this.again) {
        this.again = false;
        void this.load();
      }
    });
    return this.loading;
  }

  private async fetch(): Promise<void> {
    try {
      this.needs.set(needsInOrder((await this.api.getTeamNeeds()).needs));
      this.error.set('');
    } catch (e) {
      this.error.set(describeError(e).text);
    }
  }
}
