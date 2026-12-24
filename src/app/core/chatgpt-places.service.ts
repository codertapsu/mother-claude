import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';

import { chatGptPlan } from './chatgpt';
import { ChatGptService } from './chatgpt.service';
import { computerNoun, tr } from './i18n/i18n';
import { grantedByPeer } from './machines';
import { MachinesService } from './machines.service';
import { PlanWindow } from './models';
import { ResourcesService } from './resources.service';

/** A computer whose ChatGPT can be used from here. */
export interface ChatGptPlace {
  /** The paired computer's id; '' for this one. */
  machine: string;
  name: string;
  /** Its plan by name (`Plus`). */
  plan: string;
  windows: PlanWindow[];
  /** The plan is used up for now. */
  usedUp: boolean;
}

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

  /** The paired computers that have it, the one with the most of its plan
   * left first. */
  readonly elsewhere = computed<ChatGptPlace[]>(() => {
    const v = this.machines.view();
    if (!v?.enabled) return [];
    const places = v.peers.flatMap((p) => {
      const c = this.resources.of(p.id)?.has?.chatgpt;
      if (!p.online || grantedByPeer(p, 'control') === false || c?.state !== 'ready') return [];
      const { plan, windows = [], usedUp } = c;
      return [{ machine: p.id, name: p.name, plan: chatGptPlan(plan), windows, usedUp }];
    });
    return places.sort((a, b) => +a.usedUp - +b.usedUp || fill(a) - fill(b));
  });

  /** This computer's own, when a conversation can start with it. */
  readonly here = computed<ChatGptPlace | null>(() => {
    if (!this.own.ready()) return null;
    const v = this.own.view();
    const usedUp = !!this.resources.of()?.has?.chatgpt.usedUp;
    const windows = v?.usage?.windows ?? [];
    const plan = chatGptPlan(v?.account?.plan);
    const name = tr('this {computer}', { computer: computerNoun() });
    return { machine: '', name, plan, windows, usedUp };
  });

  /** Where a conversation starts unless another computer is chosen: here,
   * else — also when this one's plan is used up — where it can. */
  readonly best = computed<ChatGptPlace | null>(() => {
    const here = this.here();
    if (here && !here.usedUp) return here;
    const there = this.elsewhere()[0];
    return there && !there.usedUp ? there : (here ?? there ?? null);
  });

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

  /** Ask once, and follow what changes from then on. */
  follow(): void {
    this.followed.set(true);
    this.own.ensureLoaded();
  }
}

function fill(p: ChatGptPlace): number {
  return Math.max(0, ...p.windows.map((w) => w.pct));
}
