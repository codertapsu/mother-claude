// A team's checks on several computers (docs/TEAMS.md "Checks on other
// computers"): what a start, a resume or a change of settings asks about
// them before it happens, where a check may run, and how a run goes by
// computer. Labels are translated where they are made (`tr`).

import { signal } from '@angular/core';

import { ApiError } from './api.service';
import { hasWhat, needsOf } from './computers';
import { tr } from './i18n/i18n';
import { Resources } from './resources';
import {
  Check,
  CommandToConfirm,
  GateRun,
  GateStep,
  GateWait,
  GoalPackage,
  TeamGoal,
  checksOf,
  gatePending,
  Integration,
} from './teams';

/** What goes with a start, a resume or a change of settings whose checks
 * asked something first. */
export interface ChecksAnswer {
  /** The SHA-256 of the commands the person confirmed. */
  acceptCommand?: string;
  /** The computer each check runs on, by the check's id. */
  checkMachines?: Record<string, string>;
}

// ───────────────────────────────────────────── what is asked before it runs

/** `409 choose_computer`: a check names a system and several of your
 * computers are of it. */
export interface ComputerToChoose {
  /** The check's id. */
  check: string;
  /** The question, in the server's words. */
  message: string;
  computers: { id: string; name: string; online: boolean }[];
}

const str = (v: unknown): string => (typeof v === 'string' ? v : '');
const records = (v: unknown): Record<string, unknown>[] =>
  Array.isArray(v)
    ? v.filter((x): x is Record<string, unknown> => !!x && typeof x === 'object')
    : [];

/** The commands a start or resume must confirm first (`409
 * confirm_command`): the gate's, or every check's with its check, the
 * computer it runs on and the files it brings back; else `null`. */
export function commandToConfirm(e: unknown): CommandToConfirm | null {
  if (!(e instanceof ApiError) || e.code !== 'confirm_command') return null;
  const commands = records(e.extra['commands']).map((c) => {
    const files = Array.isArray(c['files']) ? c['files'].map(str).filter(Boolean) : [];
    return {
      id: str(c['id']),
      ...(str(c['title']) ? { title: str(c['title']) } : {}),
      cmd: str(c['cmd']),
      ...(str(c['computer']) ? { computer: str(c['computer']) } : {}),
      ...(str(c['machine']) ? { machine: str(c['machine']) } : {}),
      ...(files.length ? { files } : {}),
    };
  });
  return {
    command: e.detail('command'),
    sha256: e.detail('sha256'),
    ...(commands.length ? { commands } : {}),
  };
}

/** The computer a check needs chosen first (`409 choose_computer`); else
 * `null`. */
export function computerToChoose(e: unknown): ComputerToChoose | null {
  if (!(e instanceof ApiError) || e.code !== 'choose_computer') return null;
  const computers = records(e.extra['computers'])
    .map((c) => ({ id: str(c['id']), name: str(c['name']), online: c['online'] === true }))
    .filter((c) => !!c.id);
  const check = str(e.extra['check']);
  return check && computers.length ? { check, message: e.message, computers } : null;
}

/**
 * What a start, a resume or a change of settings is asked about its checks
 * before it happens: on which computer one runs, where several are what it
 * names, then whether its commands are trusted. A screen sends its request
 * with [answer]; when it is refused, [asked] says whether that was one of
 * these questions, which `mc-checks-ask` then shows.
 */
export class ChecksAsk {
  readonly command = signal<CommandToConfirm | null>(null);
  readonly computer = signal<ComputerToChoose | null>(null);
  private readonly machines = signal<Record<string, string>>({});

  /** What goes with the request; `accept`: the SHA-256 just confirmed. */
  answer(accept?: string): ChecksAnswer {
    const machines = this.machines();
    return {
      ...(accept ? { acceptCommand: accept } : {}),
      ...(Object.keys(machines).length ? { checkMachines: machines } : {}),
    };
  }

  /** Whether refusal `e` is one of these questions: it is shown then. One
   * that comes back after its answer (`accept`) is said as any refusal. */
  asked(e: unknown, accept?: string): boolean {
    const computer = computerToChoose(e);
    if (computer && !this.machines()[computer.check]) {
      this.command.set(null);
      this.computer.set(computer);
      return true;
    }
    const command = accept ? null : commandToConfirm(e);
    this.computer.set(null);
    this.command.set(command);
    return !!command;
  }

  /** The computer for the check that is asked about. */
  choose(id: string): void {
    const c = this.computer();
    if (!c) return;
    this.machines.update((m) => ({ ...m, [c.check]: id }));
    this.computer.set(null);
  }

  /** Nothing is asked any more; what was chosen is forgotten. */
  clear(): void {
    this.command.set(null);
    this.computer.set(null);
    this.machines.set({});
  }
}

// ───────────────────────────────────────────────── where a check may run

/** A computer, as a check's choices name it. */
export interface CheckComputer {
  id: string;
  name: string;
  online: boolean;
  /** This computer, the one the team runs on. */
  here: boolean;
}

/** This computer and the paired ones. */
export interface KnownComputers {
  self: { id: string; name: string; os: string };
  peers: readonly { id: string; name: string; os: string; online: boolean }[];
  /** What a computer (its id; none: this one) said it has. */
  has?: (id?: string) => Resources | undefined;
}

/** The checks of `i` that name a computer and have a command, in order. */
export function checksElsewhere(i: Integration | undefined): Check[] {
  return checksOf(i).filter((c) => !!str(c.machine).trim() && !!str(c.cmd).trim());
}

/** The computers a check that names `spec` may run on, as the server
 * settles it (`computers::pick`): this one first when it is what the check
 * names, then the paired ones that are. Without a choice it is the first
 * when that is this one, or the only one. */
export function computersFor(spec: string, all: KnownComputers): CheckComputer[] {
  const s = spec.trim();
  const same = (c: { id: string; name: string }) =>
    c.id === s || c.name.toLowerCase() === s.toLowerCase();
  const here: CheckComputer = {
    id: all.self.id,
    name: all.self.name,
    online: true,
    here: true,
  };
  const peer = (p: KnownComputers['peers'][number]): CheckComputer => ({
    id: p.id,
    name: p.name,
    online: p.online,
    here: false,
  });
  const needs = needsOf(s);
  if (needs) {
    const fits = (os: string, id?: string) => hasWhat(needs, os, all.has?.(id));
    return [
      ...(fits(all.self.os) ? [here] : []),
      ...all.peers.filter((p) => fits(p.os, p.id)).map(peer),
    ];
  }
  if (s.startsWith('os:')) {
    const os = s.slice(3).trim();
    return [
      ...(all.self.os === os ? [here] : []),
      ...all.peers.filter((p) => p.os === os).map(peer),
    ];
  }
  if (same(all.self)) return [here];
  const byId = all.peers.find((p) => p.id === s);
  return byId ? [peer(byId)] : all.peers.filter(same).map(peer);
}

// ─────────────────────────────────────────────────── a run, by computer

/** What one computer runs of a run, its steps in turn. */
export interface GateLane {
  /** The paired computer's id; '' for this one. */
  machine: string;
  name: string;
  steps: GateStep[];
  /** Why its steps wait for it, and since when. */
  waits?: GateWait;
  /** What waits there are only files its command made. */
  filesOnly: boolean;
}

/** Whether some of a run goes to another computer. */
export function gateSplit(g: GateRun | null | undefined): boolean {
  return !!g?.steps?.some((s) => !!s.machine);
}

/** A run's steps by computer, in the order of each one's first step: one
 * lane for a run on this computer alone. */
export function gateLanes(g: GateRun | null | undefined): GateLane[] {
  const lanes: GateLane[] = [];
  for (const s of g?.steps ?? []) {
    const machine = s.machine ?? '';
    let lane = lanes.find((l) => l.machine === machine);
    if (!lane) {
      lane = { machine, name: s.machineName ?? '', steps: [], filesOnly: false };
      lanes.push(lane);
    }
    lane.steps.push(s);
  }
  for (const l of lanes) {
    if (!gatePending(g ?? undefined)) continue;
    const waiting = l.steps.filter((s) => s.state === 'queued' && !!s.waits);
    // While something runs there, what is left waits for its turn only.
    if (!waiting.length || l.steps.some((s) => s.state === 'running')) continue;
    l.waits = waiting[0].waits;
    l.filesOnly = l.steps.filter((s) => s.state === 'queued').every((s) => !!s.coming);
  }
  return lanes;
}

// ──────────────────────────────────────────────────────────── packages

/** A package file's own name. */
export function fileName(path: string): string {
  return path.split('/').pop() || path;
}

/** Whether a package was made of an earlier version than the one the
 * goal's final review reads (or approved). */
export function packageOutdated(g: TeamGoal, p: GoalPackage): boolean {
  const head = g.review?.head;
  return !!p.commit && !!head && p.commit !== head;
}

/** What a run's files on their way here are, in words: "2 files". */
export function filesWords(n: number): string {
  return n === 1 ? tr('1 file') : tr('{n} files', { n });
}
