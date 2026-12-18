import { computerNoun, tr } from './i18n/i18n';
import type { RestartStop } from './models';

/**
 * Sessions a restart stopped (`claude::restarts`): the ones that were
 * running when the computer or Mother Claude restarted stay in Sessions
 * (*Stopped by a restart*) until continued or dismissed — or, when the
 * person chose a number of days in Settings › Session list, until those
 * days have passed. Each session's mark comes with its summary
 * (`SessionSummary.restart`); `GET /api/restarts` answers this view and
 * `{t:'restarts'}` says it changed.
 */

/** How long marks are kept, and how many there are now. */
export interface RestartsView {
  /** Days a mark is kept for; null: until continued or dismissed. */
  keepDays: number | null;
  maxKeepDays: number;
  count: number;
}

/** `{t:'restarts'}`: the days changed, or every mark was dismissed. */
export interface RestartsFrame {
  t: 'restarts';
}

/** The most days a mark may be kept for (the server's `MAX_KEEP_DAYS`). */
export const MAX_KEEP_DAYS = 365;

/** Read the server's answer tolerantly (a newer server may add more). */
export function normalizeRestarts(raw: unknown): RestartsView {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;
  const days = r['keepDays'];
  const max = r['maxKeepDays'];
  return {
    keepDays: typeof days === 'number' && days >= 1 ? Math.floor(days) : null,
    maxKeepDays: typeof max === 'number' && max >= 1 ? Math.floor(max) : MAX_KEEP_DAYS,
    count: typeof r['count'] === 'number' ? r['count'] : 0,
  };
}

/** What stopped it, in words: on this computer, or on `machine` (another
 * computer's name). */
export function restartText(r: RestartStop, machine?: string | null): string {
  if (r.cause === 'app') {
    return machine
      ? tr('Stopped when Mother Claude on {name} closed', { name: machine })
      : tr('Stopped when Mother Claude closed');
  }
  return machine
    ? tr('Stopped when {name} restarted', { name: machine })
    : tr('Stopped when your {computer} restarted', { computer: computerNoun() });
}
