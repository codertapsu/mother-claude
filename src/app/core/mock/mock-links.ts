// The demo's teams that work for a team (docs/TEAMS.md), as the server's
// `orchestration::links` answers: the link a team keeps, the copy it works
// in, the teams a lead asks for, and what ends only once you confirmed it.
// `MockTeams` keeps the teams and their boards; this knows what is between
// them.

import type {
  CopyPreview,
  Linked,
  StartLink,
  TeamLink,
  TeamRequest,
  TeamSlot,
} from '../team-links';
import type { RoleView, TeamGoal, TeamMessage, TeamNeed, TeamTask, TeamView } from '../teams';

const M = 60_000;
const GB = 1024 ** 3;

/** What of `MockTeams` this reads and changes. */
export interface LinkedTeams {
  readonly teams: ReadonlyMap<string, TeamView>;
  readonly tasks: ReadonlyMap<string, TeamTask[]>;
  readonly goals: ReadonlyMap<string, TeamGoal[]>;
  desktop(): boolean;
  exists(path: string): boolean;
  /** A folder was made here. */
  make(path: string): void;
  update(team: TeamView, f: (t: TeamView) => void): TeamView;
}

const ended = (s: string) => ['done', 'failed', 'cancelled'].includes(s);
const text = (v: unknown): string => (typeof v === 'string' ? v.trim() : '');

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function fail(status: number, code: string, message: string, extra: object = {}): Response {
  return json({ error: { code, message, ...extra } }, status);
}

export class MockLinks {
  /** The copies made here, by their folder: the project each is of. */
  private readonly copies = new Map<string, string>();
  /** The teams each team's template names. */
  private readonly slots = new Map<string, TeamSlot[]>();
  private readonly requests = new Map<string, TeamRequest[]>();

  constructor(private readonly host: LinkedTeams) {}

  // ─────────────────────────────────────────────── what a view says

  /** What `t`'s view says of the teams beside it. */
  view(t: TeamView): void {
    const all = [...this.host.teams.values()];
    const led = all.filter((x) => x.id !== t.id && x.ledBy?.team === t.id);
    t.leads = led.length ? led.map((x) => ({ team: x.id, label: x.label })) : undefined;
    const slots = this.slots.get(t.id) ?? [];
    t.teamSlots = slots.length
      ? slots.map((s) => {
          const by = led.find((x) => x.ledBy?.slot === s.id);
          return {
            ...s,
            templateName: 'Module team',
            ...(by ? { started: { team: by.id, label: by.label } } : {}),
          };
        })
      : undefined;
    const open = (this.requests.get(t.id) ?? []).filter((r) => !r.decided);
    t.teamRequests = open.length ? structuredClone(open) : undefined;
  }

  /** Whether what goal `g` waits for is the leading lead's to give. */
  asksLeader(t: TeamView, g: TeamGoal): boolean {
    const l = t.ledBy;
    const leader = l && this.host.teams.get(l.team);
    if (!l || !leader || leader.stopped) return false;
    return l.plans === 'lead' && g.from?.team === l.team && !g.forUser;
  }

  needs(t: TeamView): TeamNeed[] {
    const out: TeamNeed[] = [];
    for (const r of this.requests.get(t.id) ?? []) {
      if (r.decided) continue;
      out.push({
        kind: 'teamRequest',
        since: r.createdAt,
        title: r.slot.title,
        detail: `The lead asks for a ${r.slot.title} team (${r.slot.id}): start or decline it.`,
        request: r.id,
      });
    }
    for (const led of this.host.teams.values()) {
      if (led.ledBy?.team !== t.id || !led.stopped) continue;
      const waits = this.tasksFor(t, led.id).filter((k) => k.status === 'todo');
      if (!waits.length) continue;
      const more = waits.length > 1 ? ` (and ${waits.length - 1} more)` : '';
      out.push({
        kind: 'teamStopped',
        title: waits[0].title,
        detail: `Task ${waits[0].id} waits for the ${led.label} team${more}, which is stopped: resume that team, or cancel the task.`,
        task: waits[0].id,
        waitsFor: { team: led.id, label: led.label },
      });
    }
    return out;
  }

  // ───────────────────────────────────────────────── starting one

  /** The link a start asks for, or why not. */
  check(b: unknown, project: string): TeamLink | Response | undefined {
    if (!b) return undefined;
    const asked = b as StartLink;
    const leader = this.host.teams.get(asked.team);
    if (!leader) {
      return fail(404, 'team_not_found', 'The team it is to work for is not there.');
    }
    if (leader.ledBy) {
      return fail(
        409,
        'team_is_led',
        `${leader.label} works for ${leader.ledBy.label} itself: a team that works for another leads none.`,
      );
    }
    const request = (this.requests.get(leader.id) ?? []).find((r) => r.id === asked.request);
    if (asked.request !== undefined && request?.decided !== undefined) {
      return fail(409, 'request_decided', 'It was answered already.');
    }
    const slot =
      request?.slot ?? (this.slots.get(leader.id) ?? []).find((s) => s.id === asked.slot);
    const copy = this.copies.get(project) === leader.project;
    const mount = asked.mount ?? slot?.mount;
    return {
      team: leader.id,
      label: leader.label,
      copy,
      plans: asked.plans ?? 'lead',
      ...((asked.owns ?? slot?.owns)?.length ? { owns: asked.owns ?? slot?.owns } : {}),
      ...(slot ? { slot: slot.id } : {}),
      ...(!copy && mount ? { mount } : {}),
    };
  }

  /** The project `path` is a copy of. */
  copyOf(path: string): string | undefined {
    return this.copies.get(path);
  }

  /** `team` runs now: its leading team names it, and the request it was
   * started from is answered. */
  joined(team: TeamView, link: StartLink | undefined, slots?: TeamSlot[]): void {
    if (slots?.length) this.slots.set(team.id, slots);
    const leader = team.ledBy && this.host.teams.get(team.ledBy.team);
    if (!leader) return;
    const list = this.requests.get(leader.id) ?? [];
    this.requests.set(
      leader.id,
      list.map((r) =>
        r.id === link?.request
          ? { ...r, team: team.id, decided: { allow: true, by: 'desktop', at: Date.now() } }
          : r,
      ),
    );
    this.host.update(leader, () => undefined);
  }

  /** `POST /teams/copies`. */
  copy(b: Record<string, unknown>): Response {
    if (!this.host.desktop()) {
      return fail(403, 'desktop_only', 'Only the desktop app can do this.');
    }
    const project = text(b['project']);
    const parent = text(b['parent']).replace(/\/+$/, '') || project.replace(/\/[^/]+$/, '');
    const name = text(b['name']) || `${project.split('/').pop()}-copy`;
    const path = `${parent}/${name}`;
    const exists =
      this.copies.has(path) || [...this.host.teams.values()].some((t) => t.project === path);
    if (b['dryRun'] === true) {
      const preview: CopyPreview & { project: string } = {
        project,
        parent,
        name,
        path,
        exists,
        branch: 'main',
        files: 1204,
        needsBytes: 38 * 1024 ** 2,
        freeBytes: 122 * GB,
        fits: true,
        carried: ['.env.example.local'],
        carriedCount: 1,
        ignoredBytes: 640 * 1024 ** 2,
        uncommitted: 2,
      };
      return json(preview);
    }
    if (exists) {
      return fail(409, 'folder_exists', `${path} exists already: choose another name.`);
    }
    this.copies.set(path, project);
    this.host.make(path);
    const commit = '4b825dc642cb6eb9a060e54bf8d69288fbee4904';
    return json({ path, name, copyOf: project, branch: 'main', commit }, 201);
  }

  // ──────────────────────────────── changing it, and what a lead asked for

  /** `/teams/{id}/link`, `/teams/{id}/team-requests…`; `null`: neither. */
  route(team: TeamView, rest: string, method: string, b: Record<string, unknown>): Response | null {
    if (rest === 'link' && method === 'PATCH') {
      if (!team.ledBy) {
        return fail(409, 'team_not_led', 'This team works for no other team.');
      }
      return json(
        this.host.update(team, (t) => {
          const l = t.ledBy as TeamLink;
          if (b['plans'] === 'lead' || b['plans'] === 'user') l.plans = b['plans'];
          if (Array.isArray(b['owns'])) l.owns = b['owns'].map(text).filter(Boolean);
          if (typeof b['mount'] === 'string') l.mount = text(b['mount']) || undefined;
        }),
      );
    }
    const list = this.requests.get(team.id) ?? [];
    if (rest === 'team-requests' && method === 'GET') {
      return json({ requests: [...list].reverse() });
    }
    const m = /^team-requests\/(\d+)$/.exec(rest);
    if (!m || method !== 'POST') return null;
    const r = list.find((x) => x.id === Number(m[1]));
    if (!r) {
      return fail(404, 'request_not_found', `${team.label} has no team request ${m[1]}.`);
    }
    if (r.decided) return fail(409, 'request_decided', 'It was answered already.');
    if (b['allow'] !== false) {
      return fail(
        422,
        'start_it',
        'Start the team to grant it (POST /api/teams with ledBy.request), or decline it (allow: false).',
      );
    }
    const reason = text(b['reason']);
    r.decided = {
      allow: false,
      by: this.host.desktop() ? 'desktop' : 'Phone',
      at: Date.now(),
      ...(reason ? { reason } : {}),
    };
    return json(this.host.update(team, () => undefined));
  }

  // ───────────────────────────────────────── what another team waits for

  private tasksFor(leader: TeamView, team: string): TeamTask[] {
    const all = this.host.tasks.get(leader.id) ?? [];
    return all.filter((t) => t.team?.id === team && !ended(t.status));
  }

  /** The leading team's tasks that wait for `team`. */
  private asked(team: TeamView): Linked[] {
    const leader = team.ledBy && this.host.teams.get(team.ledBy.team);
    if (!leader || leader.stopped) return [];
    return this.tasksFor(leader, team.id)
      .filter((t) => t.status === 'todo')
      .map((t) => ({
        team: leader.id,
        label: leader.label,
        leads: true,
        task: t.id,
        goal: t.team?.goal,
        title: t.title,
        openTasks: 0,
      }));
  }

  /** The goals `leader` gave that are open on other teams' boards. */
  private given(leader: TeamView): Linked[] {
    const led = [...this.host.teams.values()].filter((t) => t.ledBy?.team === leader.id);
    return led.flatMap((t) =>
      (this.host.goals.get(t.id) ?? [])
        .filter((g) => g.from?.team === leader.id && !ended(g.status))
        .map((g) => ({
          team: t.id,
          label: t.label,
          leads: false,
          task: g.from?.task,
          goal: g.id,
          title: g.title,
          openTasks: (this.host.tasks.get(t.id) ?? []).filter(
            (k) => k.goalId === g.id && !ended(k.status),
          ).length,
        })),
    );
  }

  /** `409 confirm_links` while another team is linked to what ends. */
  confirm(
    team: TeamView,
    what: 'stop' | 'remove' | { task: number } | { goal: number },
    confirmed: boolean,
  ): Response | null {
    if (confirmed) return null;
    let links: Linked[];
    if (typeof what === 'string') {
      const asked = this.asked(team);
      links = asked.length ? asked : this.given(team);
    } else if ('task' in what) {
      links = this.given(team).filter((l) => l.task === what.task);
    } else {
      const tasks = (this.host.tasks.get(team.id) ?? []).filter((t) => t.goalId === what.goal);
      const asked = this.asked(team).filter((l) => l.goal === what.goal);
      links = asked.length
        ? asked
        : this.given(team).filter((l) => tasks.some((t) => t.id === l.task));
    }
    if (!links.length) return null;
    const list = links.map((l) => `${l.label}: «${l.title}»`).join(', ');
    return fail(409, 'confirm_links', `Another team is linked to it: ${list}.`, { links });
  }

  // ─────────────────────────────────────────────────────────── the demo

  /** The demo's application of several teams: `superapp` leads, and
   * `superapp-pay` works for it in a copy — one task handed over and in
   * review, one whose plan waits for the leading lead. */
  seed(now: number, roleView: (label: string, id: string, title: string) => RoleView): Seed[] {
    const app = '/Users/marcus/dev/superapp';
    const lead = 'lead (lead)';
    const shop: TeamView = {
      id: 'tm_demo00000002',
      project: app,
      label: 'superapp',
      templateId: 'app-and-api',
      templateName: 'Several teams, one application',
      account: 'default',
      stopped: false,
      createdAt: now - 3 * 24 * 60 * M,
      integration: { branch: 'main', finish: 'keep' },
      idleStopMinutes: 30,
      reviews: true,
      approvals: { plan: 'user' },
      roles: [
        {
          ...roleView('superapp', 'lead', 'Lead'),
          lead: true,
          state: 'stopped',
          rests: true,
          sessionId: 'c4d5e6f7-0000-4000-8000-00000000c001',
          startedAt: now - 90 * M,
        },
        roleView('superapp', 'contracts', 'Contracts'),
      ],
      counts: {},
    };
    this.slots.set(shop.id, [
      {
        id: 'pay',
        title: 'Payments',
        description: 'Cards, refunds and receipts.',
        template: 'app-and-api',
        owns: ['src/pay/**', 'tests/pay/**'],
      },
      {
        id: 'map',
        title: 'Map',
        description: 'The map mini-app.',
        template: 'app-and-api',
        mount: 'apps/map',
      },
    ]);
    this.requests.set(shop.id, [
      {
        id: 1,
        byRole: 'lead',
        slot: {
          id: 'chat',
          title: 'Chat',
          description: 'Messages between a buyer and a seller.',
          template: 'app-and-api',
          owns: ['src/chat/**'],
        },
        why: 'Chat has four features of its own, and Payments is full until next week.',
        createdAt: now - 35 * M,
      },
    ]);
    const pay: TeamView = {
      ...shop,
      id: 'tm_demo00000003',
      project: '/Users/marcus/dev/superapp-pay',
      copyOf: app,
      label: 'superapp-pay',
      templateName: 'Module team',
      createdAt: now - 2 * 24 * 60 * M,
      approvals: {},
      roles: [
        {
          ...roleView('superapp-pay', 'lead', 'Lead'),
          lead: true,
          state: 'idle',
          sessionId: 'c4d5e6f7-0000-4000-8000-00000000c011',
          startedAt: now - 50 * M,
        },
        {
          ...roleView('superapp-pay', 'dev', 'Developer'),
          state: 'running',
          sessionId: 'c4d5e6f7-0000-4000-8000-00000000c012',
          startedAt: now - 40 * M,
          currentTask: 4,
        },
      ],
      ledBy: {
        team: shop.id,
        label: shop.label,
        copy: true,
        plans: 'lead',
        owns: ['src/pay/**', 'tests/pay/**'],
        slot: 'pay',
      },
    };
    this.copies.set(pay.project, app);
    const code = '0a4d55a8d778e5022fab701977c5d840bbc486d0';
    const card = 'a9993e364706816aba3e25717850c26c9cd0d89d';
    const at = { createdAt: now - 26 * 60 * M, updatedAt: now - 20 * M };
    const task = (t: Partial<TeamTask> & { id: number; title: string }): TeamTask => ({
      goal: '',
      priority: 2,
      status: 'todo',
      escalations: 0,
      createdBy: lead,
      goalId: 1,
      ...at,
      ...t,
    });
    const forPay = (goal?: number) => ({ id: pay.id, label: pay.label, goal });
    const from = (n: number) => ({ team: shop.id, label: shop.label, task: n, code });
    const shopBoard: Seed = {
      team: shop,
      goals: [
        {
          id: 1,
          title: 'Checkout in the app',
          brief:
            'A buyer pays in the app, by card first, and gets the money back when a sale fails.',
          status: 'active',
          base: code,
          createdBy: 'user (desktop)',
          ...at,
        },
      ],
      tasks: [
        task({
          id: 6,
          title: 'Invoices for companies',
          goal: 'An invoice with the company’s tax number.',
          team: forPay(),
          dependsOn: [4],
          wait: { kind: 'deps', on: [4] },
          blocked: 'Waits for task 4 to be done.',
        }),
        task({
          id: 5,
          title: 'Receipts',
          goal: 'A receipt by mail for every payment.',
          team: forPay(3),
          wait: { kind: 'team', team: pay.label, on: [3] },
          blocked: 'With the superapp-pay team: its goal 3.',
          updatedAt: now - 95 * M,
        }),
        task({
          id: 4,
          title: 'Show payments in the basket',
          goal: 'Use what Payments hands over.',
          role: 'contracts',
          dependsOn: [2],
          wait: { kind: 'deps', on: [2] },
          blocked: 'Waits for task 2 to be done.',
        }),
        task({
          id: 3,
          title: 'Refunds',
          goal: 'Give the money back when a sale fails.',
          team: forPay(2),
          acceptance: ['A refunded test card shows the refund'],
          wait: { kind: 'team', team: pay.label, on: [2] },
          blocked: 'With the superapp-pay team: its goal 2.',
        }),
        task({
          id: 2,
          title: 'Pay by card',
          goal: 'Pay by card with the contract in docs/contracts/payments.md.',
          team: forPay(1),
          status: 'review',
          review: { stage: 'final', reviewer: 'lead', round: 1 },
          work: { base: code, head: card },
          result: {
            summary: 'A buyer pays by card: the form, the call and its errors.',
            branch: 'mother-claude/superapp-pay-2',
            changed: { files: 6, added: 412, removed: 18, names: ['src/pay/form.ts'] },
          },
          history: [
            {
              at: now - 21 * M,
              by: 'the superapp-pay team',
              action: 'status',
              detail: 'todo → review',
            },
          ],
        }),
        task({
          id: 1,
          title: 'The payment contract',
          goal: 'What the app and Payments agree on.',
          role: 'contracts',
          status: 'done',
          endedAt: now - 25 * 60 * M,
        }),
      ],
      messages: [
        {
          id: 1,
          at: now - 14 * M,
          from: 'lead',
          to: 'superapp-pay/lead',
          toTeam: { team: pay.id, label: pay.label },
          task: 3,
          text: 'Amounts are in cents from now on: docs/contracts/payments.md says it. Plan refunds on that.',
        },
        {
          id: 2,
          at: now - 13 * M,
          from: 'superapp-pay/lead',
          fromTeam: { team: pay.id, label: pay.label },
          to: 'lead',
          text: 'Taken in. The plan for refunds is ready for you.',
        },
      ],
    };
    const payBoard: Seed = {
      team: pay,
      goals: [
        {
          id: 3,
          title: 'Receipts',
          brief: 'A receipt by mail for every payment.',
          status: 'active',
          base: code,
          from: from(5),
          createdBy: 'the superapp team',
          ...at,
        },
        {
          id: 2,
          title: 'Refunds',
          brief:
            'Give the money back when a sale fails.\n\nDone when:\n- A refunded test card shows the refund\n\n(Task 3 of the superapp team, which leads this one.)',
          status: 'planning',
          askedAt: now - 12 * M,
          from: {
            ...from(3),
            shared: {
              changed: '4bf0c2d1e8a94c0e9d3a5b7f6c1e2d3f4a5b6c7d',
              files: ['docs/contracts/payments.md'],
              count: 1,
              toldAt: now - 15 * M,
            },
          },
          createdBy: 'the superapp team',
          ...at,
        },
        {
          id: 1,
          title: 'Pay by card',
          brief: 'Pay by card with the contract in docs/contracts/payments.md.',
          status: 'done',
          base: code,
          from: from(2),
          report: 'A buyer pays by card: the form, the call and its errors.',
          finish: { step: 'handOver', commit: card, at: now - 21 * M, by: lead },
          endedAt: now - 21 * M,
          createdBy: 'the superapp team',
          ...at,
        },
      ],
      tasks: [
        task({
          id: 4,
          title: 'Send the receipt by mail',
          goal: 'After a payment went through, once.',
          role: 'dev',
          goalId: 3,
          status: 'in_progress',
          claimedBy: 'c4d5e6f7-0000-4000-8000-00000000c012',
          updatedAt: now - 18 * M,
        }),
        task({
          id: 3,
          title: 'The receipt',
          goal: 'What it says, in both languages.',
          role: 'dev',
          goalId: 3,
          status: 'done',
          endedAt: now - 45 * M,
        }),
        task({
          id: 2,
          title: 'The refund call',
          goal: 'Call the bank and write the receipt.',
          role: 'dev',
          goalId: 2,
          wait: { kind: 'goal', on: [2] },
          blocked: 'Waits for the plan of goal 2 to be approved.',
        }),
        task({
          id: 1,
          title: 'The card form',
          goal: 'A form that takes a test card.',
          role: 'dev',
          status: 'done',
          endedAt: now - 30 * M,
        }),
      ],
      messages: [
        {
          id: 1,
          at: now - 14 * M,
          from: 'superapp/lead',
          fromTeam: { team: shop.id, label: shop.label },
          to: 'lead',
          goal: 2,
          text: 'Amounts are in cents from now on: docs/contracts/payments.md says it. Plan refunds on that.',
        },
        {
          id: 2,
          at: now - 13 * M,
          from: 'lead',
          to: 'superapp/lead',
          toTeam: { team: shop.id, label: shop.label },
          text: 'Taken in. The plan for refunds is ready for you.',
        },
      ],
    };
    return [shopBoard, payBoard];
  }
}

/** One of the demo's linked teams, with its board and its thread. */
export interface Seed {
  team: TeamView;
  goals: TeamGoal[];
  tasks: TeamTask[];
  messages: TeamMessage[];
}
