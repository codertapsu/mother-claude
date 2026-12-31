import { resetClock } from '../shared/util';
import { ChatGptState, ChatGptView } from './chatgpt';
import { tr } from './i18n/i18n';
import { PlanWindow } from './models';

/**
 * What each of the user's computers has (docs/MACHINES.md "What each
 * computer has"): `GET /api/machines/resources`. Read tolerantly: another
 * computer may run another version.
 */

/** A program of the list Mother Claude looks for. */
export interface Program {
  /** Its name in the list (`docker`). */
  name: string;
  label: string;
  version?: string;
  /** Whether what it needs runs (Docker's engine). */
  running?: boolean;
}

/** ChatGPT on a computer, as it says it stands there. */
export interface ChatGptThere {
  /** [`ChatGptState`]; '' from a computer that does not say. */
  state: ChatGptState | '';
  plan?: string;
  images?: boolean;
  windows?: PlanWindow[];
  usedUp: boolean;
  /** Until when, if that computer says it (epoch ms). */
  usedUpUntil?: number;
}

/** A thing one session uses alone on a computer (docs/MACHINES.md "Taking
 * turns"). */
export interface Held {
  name: string;
  /** What the session that has it is called, and the computer it is on when that
   * is another one. */
  by: string;
  on?: string;
  /** What for. */
  note?: string;
  /** Epoch ms. */
  until: number;
  /** It is past that time, and a run of that session still uses it. */
  past?: boolean;
}

export interface Resources {
  hardware: { cpus: number; arch?: string; memory: number };
  room: {
    freeMemory: number;
    /** Percent of its processors in use over the last half minute. */
    busy?: number;
    freeDisk?: number;
    sessions: number;
    working: number;
    /** How many more sessions fit there now, by its memory. */
    fits?: number;
    /** How many more roles of teams start there now: by its memory, and its
     * user's limit on them. */
    places?: number;
  };
  /** Absent while they are looked for. */
  programs?: Program[];
  chatgpt: ChatGptThere;
  /** Its Claude sign-ins, the Default first. */
  claude: { account: string; windows?: PlanWindow[]; readAt?: number }[];
  /** What one session uses alone there now. */
  held?: Held[];
}

/** Why a computer says nothing now. */
export type SilentBecause =
  'offHere' | 'offThere' | 'offline' | 'update' | 'notAllowed' | 'unheard';

export interface ComputerResources {
  machine: string;
  name: string;
  os: string;
  online: boolean;
  /** What it said last; absent when it never did. */
  has?: Resources;
  heardAt?: number;
  silent?: SilentBecause;
}

/** `GET /api/machines/resources`. */
export interface AllResources {
  here: ComputerResources;
  machines: ComputerResources[];
}

const GIB = 1024 ** 3;

/** `41 GB`, `3.5 GB`: whole ones from ten on. */
export function gigabytes(bytes: number): string {
  const gb = bytes / GIB;
  return `${gb >= 10 ? Math.round(gb) : Math.round(gb * 10) / 10} GB`;
}

/** How full a plan is, in a few words: `5 hours 42 %, week 10 %`. */
export function planFill(windows: readonly PlanWindow[] | undefined): string {
  const pct = (key: string) => windows?.find((w) => w.key === key)?.pct;
  const [five, week] = [pct('five_hour'), pct('seven_day')];
  return [
    five === undefined ? '' : tr('5 hours {n} %', { n: Math.round(five) }),
    week === undefined ? '' : tr('week {n} %', { n: Math.round(week) }),
  ]
    .filter(Boolean)
    .join(', ');
}

/** That its plan is used up, and until when, if that is known; '' while there
 * is room. */
export function usedUpLine(c: Pick<ChatGptThere, 'usedUp' | 'usedUpUntil'>): string {
  if (!c.usedUp) return '';
  const time = resetClock(c.usedUpUntil);
  return time ? tr('used up until {time}', { time }) : tr('used up for now');
}

/** What to know before a conversation starts on a plan that is used up (`claude`:
 * Claude goes on with it; `folder`: it works in one that is not ChatGPT's own, so
 * only where Claude Code may); '' while there is room. */
export function usedUpNotice(
  c: Pick<ChatGptView, 'usedUp' | 'usedUpUntil'>,
  claude: boolean,
  folder = false,
): string {
  if (!c.usedUp) return '';
  const time = resetClock(c.usedUpUntil);
  if (claude && folder) {
    return time
      ? tr(
          'This ChatGPT plan is used up until {time}: Claude goes on with what you start now, in a folder where you have used Claude Code. Pictures wait.',
          { time },
        )
      : tr(
          'This ChatGPT plan is used up for now: Claude goes on with what you start now, in a folder where you have used Claude Code. Pictures wait.',
        );
  }
  if (claude) {
    return time
      ? tr(
          'This ChatGPT plan is used up until {time}: Claude goes on with what you start now. Pictures wait.',
          { time },
        )
      : tr(
          'This ChatGPT plan is used up for now: Claude goes on with what you start now. Pictures wait.',
        );
  }
  return time
    ? tr('This ChatGPT plan is used up until {time}.', { time })
    : tr('This ChatGPT plan is used up for now.');
}

/** ChatGPT on a computer, in a word or two. */
export function chatGptThere(state: string): string {
  switch (state) {
    case 'ready':
      return tr('ready');
    case 'signedOut':
      return tr('not signed in');
    case 'off':
      return tr('installed, not turned on');
    case 'missing':
      return tr('not installed');
    case 'tooOld':
      return tr('needs an update');
    case 'checking':
      return tr('being checked');
    case '':
      return tr('not known now');
    default:
      return tr('does not answer');
  }
}

/** A program and its version: `Docker 29.10.2`. */
export function programText(p: Program): string {
  const name = p.version ? `${p.label || p.name} ${p.version}` : p.label || p.name;
  return p.running === false ? tr('{program} (its engine is off)', { program: name }) : name;
}

/** The room it has now, in one line; '' before it was measured. */
export function roomLine(r: Resources): string {
  const { hardware, room } = r;
  if (!hardware.memory) return '';
  return [
    tr('{free} of {total} memory free', {
      free: gigabytes(room.freeMemory),
      total: gigabytes(hardware.memory),
    }),
    room.busy === undefined
      ? tr('{n} processors', { n: hardware.cpus })
      : tr('{n} processors, {busy} % busy', { n: hardware.cpus, busy: Math.round(room.busy) }),
    room.freeDisk === undefined ? '' : tr('{free} disk free', { free: gigabytes(room.freeDisk) }),
  ]
    .filter(Boolean)
    .join(' · ');
}
