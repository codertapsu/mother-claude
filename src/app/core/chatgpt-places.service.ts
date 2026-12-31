import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';

import { chatGptPlan } from './chatgpt';
import { ChatGptService } from './chatgpt.service';
import { computerNoun, tr } from './i18n/i18n';
import { MachineScopes } from './machine-scope';
import { grantedByPeer } from './machines';
import { MachinesService } from './machines.service';
import { PlanWindow } from './models';
import { ChatGptThere } from './resources';
import { ResourcesService } from './resources.service';

/** A computer whose ChatGPT can be used from here. */
export interface ChatGptPlace {
  /** The paired computer's id; '' for this one. */
  machine: string;
  name: string;
  /** Its plan by name (`Plus`). */
  plan: string;
  windows: PlanWindow[];
  /** The plan is used up for now, and until when, if OpenAI says it. */
  usedUp: boolean;
  usedUpUntil?: number;
  /** Roles of a team started here may run there. */
  runsRoles: boolean;
}

/** What a computer lists that runs ChatGPT's roles for others. */
const RUNS_ROLES = 'teamChatGpt';

/**
 * Where ChatGPT can be used from this dashboard (docs/CHATGPT.md "From your
 * other computers"): here, and on every paired computer that is on, has one
 * that is ready and lets this computer drive its sessions — as the server
 * finds it for a session (`chatgpt::elsewhere::find`).
 */
@Injectable({ providedIn: 'root' })
export class ChatGptPlacesService {
  private readonly own = inject(ChatGptService);
  private readonly resources = inject(ResourcesService);
  private readonly machines = inject(MachinesService);
  private readonly scopes = inject(MachineScopes);

  /** The paired computers that have it, the one with the most of its plan
   * left first. */
  readonly elsewhere = computed<ChatGptPlace[]>(() => {
    const v = this.machines.view();
    if (!v?.enabled) return [];
    const places = v.peers.flatMap((p) => {
      const c = this.said(p.id);
      if (!p.online || grantedByPeer(p, 'control') === false || c?.state !== 'ready') return [];
      const { plan, windows = [], usedUp, usedUpUntil } = c;
      const runsRoles = grantedByPeer(p, 'run') !== false && !!p.capabilities?.includes(RUNS_ROLES);
      const its = { plan: chatGptPlan(plan), windows, usedUp, usedUpUntil, runsRoles };
      return [{ machine: p.id, name: p.name, ...its }];
    });
    return places.sort((a, b) => +a.usedUp - +b.usedUp || fill(a) - fill(b));
  });

  /** This computer's own, when a conversation can start with it. */
  readonly here = computed<ChatGptPlace | null>(() => {
    if (!this.own.ready()) return null;
    const v = this.own.view();
    const { usedUp = false, usedUpUntil } = v ?? {};
    const windows = v?.usage?.windows ?? [];
    const plan = chatGptPlan(v?.account?.plan);
    const name = tr('this {computer}', { computer: computerNoun() });
    return { machine: '', name, plan, windows, usedUp, usedUpUntil, runsRoles: true };
  });

  /** Where a conversation starts unless another computer is chosen: here,
   * else — also when this one's plan is used up — where it can. */
  readonly best = computed<ChatGptPlace | null>(() => pick(this.here(), this.elsewhere()));

  /** Where a role of a team goes that ChatGPT runs: on `machine`, when it
   * works on that computer, else as {@link best} says of the ones that run
   * roles. */
  forRole(machine?: string): ChatGptPlace | null {
    const there = this.elsewhere().filter((p) => p.runsRoles);
    if (machine) return there.find((p) => p.machine === machine) ?? null;
    return pick(this.here(), there);
  }

  /** The ChatGPT of `place` (none: this computer's), which says what it
   * offers. */
  at(place: ChatGptPlace | null): ChatGptService {
    return place?.machine ? this.scopes.get(place.machine, ChatGptService) : this.own;
  }

  /** There is a ChatGPT to use or to finish setting up: turned on here, or
   * ready on another computer. */
  readonly any = computed(() => !!this.own.view()?.enabled || this.elsewhere().length > 0);

  private readonly followed = signal(false);

  constructor() {
    // The others are asked only once there are some.
    effect(() => {
      const v = this.machines.view();
      if (this.followed() && v?.enabled && v.peers.length) {
        untracked(() => this.resources.follow());
      }
    });
  }

  /** What a paired computer says of its ChatGPT: nothing while it says
   * nothing (what it said before may be long over). */
  said(machine: string): ChatGptThere | undefined {
    const r = this.resources.of(machine);
    return r?.silent ? undefined : r?.has?.chatgpt;
  }

  /** Ask once, and follow what changes from then on. */
  follow(): void {
    this.followed.set(true);
    this.own.ensureLoaded();
  }
}

function pick(here: ChatGptPlace | null, others: readonly ChatGptPlace[]): ChatGptPlace | null {
  if (here && !here.usedUp) return here;
  const there = others[0];
  return there && !there.usedUp ? there : (here ?? there ?? null);
}

function fill(p: ChatGptPlace): number {
  return Math.max(0, ...p.windows.map((w) => w.pct));
}
