import { Injectable, Signal, WritableSignal, inject, signal } from '@angular/core';

import { ApiService } from './api.service';
import { LaunchDefaults } from './models';

/** What was read is good this long: then a form that opens reads it again,
 * and shows it as it was meanwhile. */
const FRESH_MS = 5 * 60_000;
/** … and where Claude Code could not say its models, this long. */
const UNREAD_MS = 15_000;

interface Kept {
  value: WritableSignal<LaunchDefaults | null>;
  /** It is being read for the first time. */
  reading: WritableSignal<boolean>;
  at: number;
  loading: Promise<LaunchDefaults | null> | null;
}

/**
 * `GET /defaults` — an account's own settings, and the models and efforts it
 * can choose, as Claude Code lists them — read by the launch forms, the
 * session's pickers and wherever a model is chosen (`mc-model-select`), and
 * shared by them.
 */
@Injectable({ providedIn: 'root' })
export class DefaultsService {
  private api = inject(ApiService);
  private readonly kept = new Map<string, Kept>();
  /** The Default account's. */
  readonly defaults = this.of();

  /** An account's ('': the Default's), as last read. */
  of(account = ''): Signal<LaunchDefaults | null> {
    return this.entry(account).value;
  }

  /** An account's are being read for the first time. */
  reading(account = ''): Signal<boolean> {
    return this.entry(account).reading;
  }

  /** Read them unless they are fresh; what is known is answered at once. */
  load(account = ''): Promise<LaunchDefaults | null> {
    const k = this.entry(account);
    const known = k.value();
    const good = known?.modelsRead === false ? UNREAD_MS : FRESH_MS;
    if (known && Date.now() - k.at < good) return Promise.resolve(known);
    k.reading.set(!known);
    k.loading ??= this.api
      .getDefaults(account && account !== 'default' ? account : undefined)
      .then((d) => {
        k.at = Date.now();
        k.value.set(d);
        return d;
      })
      .catch(() => known)
      .finally(() => {
        k.loading = null;
        k.reading.set(false);
      });
    return known ? Promise.resolve(known) : k.loading;
  }

  private entry(account: string): Kept {
    const key = account === 'default' ? '' : account;
    let k = this.kept.get(key);
    if (!k) {
      k = { value: signal(null), reading: signal(false), at: 0, loading: null };
      this.kept.set(key, k);
    }
    return k;
  }
}
