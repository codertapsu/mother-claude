// The demo's application of several teams as the server reads it at once
// (docs/TEAMS.md "One application in view", `orchestration::application`),
// and its pause, going on and stop. Everything is worked out from the
// demo's teams and boards at each read, as there.

import type { AppAfter, AppGoal, AppTask, NextMove, SharedChange } from '../application';
import type { ReportRow } from '../capacity';
import type { TeamGoal, TeamNeed, TeamTask, TeamView } from '../teams';

/** What of `MockTeams` this reads and asks for. */
export interface ApplicationHost {
  readonly teams: ReadonlyMap<string, TeamView>;
  readonly tasks: ReadonlyMap<string, TeamTask[]>;
  readonly goals: ReadonlyMap<string, TeamGoal[]>;
  needs(t: TeamView): TeamNeed[];
  /** What its work cost, and by goal. */
  cost(t: TeamView): { total: ReportRow; byGoal: ReadonlyMap<number | undefined, ReportRow> };
  /** The leading lead answers what goal `g` of `t` waits for. */
  asksLeader(t: TeamView, g: TeamGoal): boolean;
  /** What a pause shows of its working roles. */
  working(t: TeamView): object[];
  pause(t: TeamView, now: boolean): void;
  goOn(t: TeamView): void;
  stop(t: TeamView): void;
}

const ended = (s: string) => ['done', 'failed', 'cancelled'].includes(s);

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function fail(code: string, message: string, extra: object = {}): Response {
  return json({ error: { code, message, ...extra } }, 409);
}

export class MockApplication {
  constructor(private readonly host: ApplicationHost) {}

  /** `/teams/{id}/application…`; null: not one of them. */
  route(team: TeamView, rest: string, method: string, b: Record<string, unknown>): Response | null {
    if (rest === 'application' && method === 'GET') return json(this.read(team));
    if (!rest.startsWith('application/') || method !== 'POST') return null;
    const all = this.teamsOf(team);
    const running = all.filter((t) => !t.stopped);
    switch (rest.slice('application/'.length)) {
      case 'pause': {
        if (!running.length) {
          return fail('team_stopped', 'Every team of it is stopped: nothing runs to pause.');
        }
        const free = running.filter((t) => !t.paused);
        const roles = free.flatMap((t) =>
          this.host.working(t).map((r) => ({ ...r, team: t.id, label: t.label })),
        );
        if (roles.length && b['confirmed'] !== true) {
          return fail('confirm_pause', "Work runs in its teams' sessions.", { roles });
        }
        for (const t of free) this.host.pause(t, b['now'] === true);
        break;
      }
      case 'unpause': {
        const held = all.filter((t) => t.paused?.whole);
        if (!held.length) return fail('not_paused', "Its teams aren't paused together.");
        for (const t of held) this.host.goOn(t);
        break;
      }
      case 'stop':
        if (!running.length) return fail('team_stopped', 'Every team of it is stopped already.');
        for (const t of running) this.host.stop(t);
        break;
      default:
        return null;
    }
    return json(this.read(this.host.teams.get(team.id) ?? team));
  }

  /** The leading team, then the ones that work for it. */
  private teamsOf(team: TeamView): TeamView[] {
    const lead = (team.ledBy && this.host.teams.get(team.ledBy.team)) || team;
    const led = [...this.host.teams.values()].filter((t) => t.ledBy?.team === lead.id);
    return [lead, ...led.sort((a, c) => a.createdAt - c.createdAt)];
  }

  private read(team: TeamView): object {
    const teams = this.teamsOf(team);
    const lead = teams[0];
    const costs = teams.map((t) => this.host.cost(t));
    const count = (t: TeamView, ...states: string[]) =>
      t.roles.filter((r) => states.includes(r.state)).length;
    return {
      lead: lead.id,
      teams: teams.map((t, i) => {
        const goals = this.host.goals.get(t.id) ?? [];
        return {
          id: t.id,
          label: t.label,
          project: t.project,
          copyOf: t.copyOf,
          templateName: t.templateName,
          ledBy: t.ledBy,
          stopped: t.stopped,
          paused: t.paused,
          sessions: {
            roles: t.roles.length,
            running: count(t, 'running', 'starting'),
            idle: count(t, 'idle'),
            waiting: count(t, 'waiting'),
          },
          goals: goals
            .filter((g) => !ended(g.status))
            .map((g) => this.goalAt(t, g, costs[i].byGoal.get(g.id)?.costUsd)),
          goalsDone: goals.filter((g) => g.status === 'done').length,
          tasks: t.id === lead.id ? [] : this.givenTo(lead, t.id),
          cost: costs[i].total,
        };
      }),
      needs: teams
        .flatMap((t) => this.host.needs(t).map((n) => ({ ...n, team: t.id, label: t.label })))
        .sort((a, c) => (a.since ?? Infinity) - (c.since ?? Infinity)),
      total: costs.map((c) => c.total).reduce(added),
      pending: 0,
      estimateNote: 'Estimates: token usage priced at first-party API rates.',
    };
  }

  private goalAt(t: TeamView, g: TeamGoal, cost: number | undefined): AppGoal {
    const tasks = (this.host.tasks.get(t.id) ?? []).filter(
      (k) => k.goalId === g.id && k.reviewOf === undefined && k.status !== 'cancelled',
    );
    const moves = this.moves(t, g, tasks).sort((a, c) => rank(a) - rank(c) || a.since - c.since);
    const told: SharedChange | undefined = g.from?.shared;
    return {
      id: g.id,
      title: g.title,
      status: g.status,
      ...(g.from ? { task: g.from.task } : {}),
      done: tasks.filter((k) => k.status === 'done').length,
      tasks: tasks.length,
      ...(moves.length ? { next: moves[0] } : {}),
      ...(moves.length > 1 ? { more: moves.length - 1 } : {}),
      ...(cost === undefined ? {} : { costUsd: cost }),
      ...(told?.toldAt ? { shared: told } : {}),
    };
  }

  /** What goal `g` waits for, as far as the demo's boards say. */
  private moves(t: TeamView, g: TeamGoal, tasks: TeamTask[]): NextMove[] {
    const out: NextMove[] = [];
    if (g.status === 'planning') {
      if (!g.askedAt) return [{ who: 'lead', kind: 'plan', since: g.updatedAt }];
      const theirs = this.host.asksLeader(t, g);
      const who = theirs ? { who: 'team' as const, team: g.from?.team } : { who: 'user' as const };
      return [{ ...who, kind: 'approve', since: g.askedAt }];
    }
    for (const k of tasks.filter((x) => !ended(x.status))) {
      const at = { task: k.id, since: k.updatedAt };
      if (k.team && k.wait?.kind === 'team') {
        out.push({ who: 'team', team: k.team.id, kind: 'work', ...at });
        // What that team's goal waits for from this one's lead.
        const their = (this.host.goals.get(k.team.id) ?? []).find((x) => x.id === k.team?.goal);
        const led = this.host.teams.get(k.team.id);
        if (their?.askedAt && led && this.host.asksLeader(led, their)) {
          out.push({ who: 'lead', kind: 'approve', task: k.id, since: their.askedAt });
        }
      } else if (k.wait) {
        continue;
      } else if (k.status === 'review') {
        const mine = k.review?.reviewer === 'user';
        out.push({ who: mine ? 'user' : 'lead', kind: 'review', ...at });
      } else if (k.status === 'todo') {
        out.push({ who: 'motherClaude', kind: 'handOut', ...at });
      } else {
        const role = t.roles.find((r) => r.id === k.role);
        out.push({ who: 'role', role: k.role, roleTitle: role?.title, kind: 'work', ...at });
      }
    }
    const over = !tasks.some((k) => !ended(k.status));
    if (over) {
      const kind = tasks.some((k) => k.status === 'done') ? 'finish' : 'tasks';
      out.push({ who: 'lead', kind, since: g.updatedAt });
    }
    return out;
  }

  /** The leading team's tasks for team `id`, each with what it waits for. */
  private givenTo(lead: TeamView, id: string): AppTask[] {
    const all = this.host.tasks.get(lead.id) ?? [];
    const after = (n: number): AppAfter[] => {
      const k = all.find((x) => x.id === n);
      if (!k) return [];
      const role = lead.roles.find((r) => r.id === k.role);
      const who = k.team
        ? { team: { team: k.team.id, label: k.team.label } }
        : { role: k.role, roleTitle: role?.title };
      return [{ task: n, title: k.title, ...who }];
    };
    return all
      .filter((k) => k.team?.id === id && !ended(k.status))
      .sort((a, c) => a.id - c.id)
      .map((k) => ({
        id: k.id,
        title: k.title,
        status: k.status,
        goal: k.goalId,
        theirGoal: k.team?.goal,
        ...(k.wait ? { wait: k.wait.kind } : {}),
        ...(k.wait && ['deps', 'merge'].includes(k.wait.kind)
          ? { after: (k.wait.on ?? []).flatMap(after) }
          : {}),
      }));
  }
}

/** What waits for you before what waits for another decision, before the
 * work under way (`application::rank`). */
function rank(m: NextMove): number {
  if (m.who === 'user') return 0;
  return ['work', 'handOut', 'checks'].includes(m.kind) ? 2 : 1;
}

function added(a: ReportRow, c: ReportRow): ReportRow {
  return {
    ...a,
    tasks: a.tasks + c.tasks,
    completed: a.completed + c.completed,
    failed: a.failed + c.failed,
    cancelled: a.cancelled + c.cancelled,
    withUsage: a.withUsage + c.withUsage,
    costUsd: a.costUsd + c.costUsd,
    tokens: a.tokens + c.tokens,
  };
}
