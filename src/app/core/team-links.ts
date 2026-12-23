// Teams that work for a team (docs/TEAMS.md): what a team says of the one
// that leads it and of the ones it leads, the copy one works in, the teams
// a lead asks for, and what stopping, removing or cancelling asks first
// when another team waits for it. Labels are translated where they are made
// (`tr`).

import { signal } from '@angular/core';

import { ApiError } from './api.service';
import { tr } from './i18n/i18n';
import type { SharedChange } from './application';
import type { ReviewState, TeamGoal, TeamView } from './teams';

/** A team, as another one names it. */
export interface TeamName {
  /** Its id. */
  team: string;
  label: string;
}

/** Who answers a team's plans and questions: the lead of the team it works
 * for, or you. */
export type LinkPlans = 'lead' | 'user';

/** The team a team works for (`TeamView.ledBy`). */
export interface TeamLink extends TeamName {
  /** It works in a copy of that team's project. */
  copy: boolean;
  plans: LinkPlans;
  /** What of its folder its roles may change; absent: all of it. */
  owns?: string[];
  /** The team of that team's template it is. */
  slot?: string;
  /** The folder of the whole application its own repository belongs at. */
  mount?: string;
  /** That team was removed. */
  gone?: boolean;
}

/** `ledBy` of a start. */
export interface StartLink {
  team: string;
  plans?: LinkPlans;
  owns?: string[];
  slot?: string;
  /** The folder of the whole its own repository belongs at ('': none). */
  mount?: string;
  /** The request of that team's lead it is started from. */
  request?: number;
}

/** A team a template names to work for its own. */
export interface TeamSlot {
  id: string;
  title: string;
  description?: string;
  /** The template it is started from (its id). */
  template: string;
  owns?: string[];
  /** It has a repository of its own, which belongs at this folder of the
   * whole; absent: it works in a copy of the project. */
  mount?: string;
  [key: string]: unknown;
}

/** One of `TeamView.teamSlots`: with the team that fills it. */
export interface TeamSlotView extends TeamSlot {
  /** Its template's name; absent: that template is not there. */
  templateName?: string;
  started?: TeamName;
}

/** A team the lead asked for (`team_propose_team`): open until you start a
 * team from it, or decline it. */
export interface TeamRequest {
  id: number;
  byRole: string;
  slot: TeamSlot;
  why: string;
  createdAt: number;
  decided?: { allow: boolean; by: string; at: number; reason?: string };
  /** The team started from it. */
  team?: string;
}

/** The team a task is for, and the goal it is there (`TeamTask.team`). */
export interface ForTeam {
  id: string;
  label: string;
  goal?: number;
}

/** The task of the leading team a goal is (`TeamGoal.from`). */
export interface GoalFrom {
  /** That team: its id, and its label. */
  team: string;
  label: string;
  task: number;
  /** The application's commit in this team's copy; absent: it works in a
   * repository of its own. */
  code?: string;
  /** What that team asked for as it sent the work back, while it stands. */
  asked?: { at: number; text: string };
  /** The change to the files the teams share this team was told of last. */
  shared?: SharedChange;
}

/** The most teams a template names, and one team leads. */
export const MAX_TEAMS = 8;
/** The longest id of a team of a template, and the most globs it owns. */
export const TEAM_SLOT_ID_MAX = 32;
export const MAX_OWNS = 50;
/** The most globs of the files its teams share. */
export const MAX_SHARED = 20;

// ─────────────────────────────────────────────── who answers for a goal

/** Whether what goal `g` waits for — its plan, the answers to its questions
 * — is the leading lead's to give (`links::asks_leader`). You may answer it
 * yourself at any time. */
export function asksLeader(team: TeamView, g: TeamGoal): boolean {
  const l = team.ledBy;
  return !!l && !l.gone && l.plans === 'lead' && g.from?.team === l.team && !g.forUser;
}

/** Whether a final review's stage is the leading lead's. */
export function atLeadingTeam(team: TeamView, s: ReviewState | undefined): boolean {
  return s?.reviewer === 'leading' && !!team.ledBy && !team.ledBy.gone;
}

/** "Works for shop, in a copy of its project". */
export function linkWords(l: TeamLink): string {
  return l.copy
    ? tr('Works for {team}, in a copy of its project', { team: l.label })
    : tr('Works for {team}, in a repository of its own', { team: l.label });
}

// ────────────────────────────────────── what another team waits for

/** One of `409 confirm_links`: something of another team that waits for what
 * is about to end (`leads`: that team leads, and its task waits), or that
 * ends or goes on without it (its goal is the work). */
export interface Linked extends TeamName {
  leads: boolean;
  task?: number;
  goal?: number;
  title: string;
  openTasks: number;
}

/** What is about to end. */
export type LinkedEnd = 'stop' | 'remove' | 'task' | 'goal';

const text = (v: unknown): string => (typeof v === 'string' ? v : '');
const count = (v: unknown): number | undefined => (typeof v === 'number' ? v : undefined);

/** What of other teams a stop, a removal or a cancel touches (`409
 * confirm_links`); else `null`. */
export function linksToConfirm(e: unknown): Linked[] | null {
  if (!(e instanceof ApiError) || e.code !== 'confirm_links') return null;
  const links = Array.isArray(e.extra['links']) ? e.extra['links'] : [];
  return links
    .filter((l): l is Record<string, unknown> => !!l && typeof l === 'object')
    .map((l) => ({
      team: text(l['team']),
      label: text(l['label']),
      leads: l['leads'] === true,
      task: count(l['task']),
      goal: count(l['goal']),
      title: text(l['title']),
      openTasks: count(l['openTasks']) ?? 0,
    }));
}

/** One of them, in a sentence. */
export function linkedWords(l: Linked): string {
  if (l.leads) {
    return tr('Task {task} “{title}” of the {team} team waits for it.', {
      task: l.task ?? '',
      title: l.title,
      team: l.label,
    });
  }
  if (l.goal === undefined) return tr('The {team} team works for it.', { team: l.label });
  const what = { team: l.label, goal: l.goal, title: l.title, n: l.openTasks };
  if (l.openTasks === 1) {
    return tr('The {team} team works on it: goal {goal} “{title}”, with 1 open task.', what);
  }
  return l.openTasks
    ? tr('The {team} team works on it: goal {goal} “{title}”, with {n} open tasks.', what)
    : tr('The {team} team works on it: goal {goal} “{title}”.', what);
}

/** What becomes of them. */
export function linkedOutcome(end: LinkedEnd, links: readonly Linked[]): string {
  const leads = links.some((l) => l.leads);
  switch (end) {
    case 'stop':
      return leads
        ? tr('They wait until this team runs again.')
        : tr(
            'They go on with what they have. Until this team runs again nothing more is handed to them or taken over from them, and what they ask its lead is yours to answer.',
          );
    case 'remove':
      return leads
        ? tr(
            'Without this team they fail, and that team’s lead decides what becomes of them. This team’s goals for them are cancelled, and what it made so far stays in its folder.',
          )
        : tr(
            'Each becomes a team of its own: what it asks is yours to answer, and its work stays in its own folder.',
          );
    case 'task':
      return tr('That goal is cancelled with the task.');
    default:
      return leads
        ? tr('Cancelled, the goal fails that task.')
        : tr('Those goals are cancelled with it.');
  }
}

/**
 * What a stop, a removal or a cancel asks first when another team waits for
 * it. A screen sends its request with [confirmed]; refused, [asked] says
 * whether that was this question, which `mc-links-ask` then shows, and does
 * the request again once you confirm.
 */
export class LinksAsk {
  readonly links = signal<Linked[] | null>(null);
  readonly end = signal<LinkedEnd>('stop');
  private again: (() => void) | null = null;

  /** Whether refusal `e` is this question: it is shown then, and `again`
   * sends the request with the answer. */
  asked(e: unknown, end: LinkedEnd, again: () => void): boolean {
    const links = linksToConfirm(e);
    if (!links) return false;
    this.end.set(end);
    this.again = again;
    this.links.set(links);
    return true;
  }

  confirm(): void {
    const again = this.again;
    this.clear();
    again?.();
  }

  clear(): void {
    this.links.set(null);
    this.again = null;
  }
}

// ────────────────────────────────────────────────── a copy of a project

/** `POST /api/teams/copies` (the desktop only). */
export interface CopyBody {
  /** The project it is a copy of. */
  project: string;
  /** The folder it goes in; absent: the one the project is in. */
  parent?: string;
  name?: string;
  /** Only say what it would hold and take. */
  dryRun?: boolean;
}

/** What a copy would hold and take (`dryRun`). */
export interface CopyPreview {
  path: string;
  parent: string;
  name: string;
  /** Something is there already. */
  exists: boolean;
  /** The branch it is made of; absent: no branch is checked out. */
  branch?: string;
  files: number;
  needsBytes: number;
  freeBytes?: number;
  fits: boolean;
  /** The files git ignores that come along (`.worktreeinclude`): the first
   * of them, and how many. */
  carried: string[];
  carriedCount: number;
  /** What git ignores there takes this much: the copy makes its own. */
  ignoredBytes: number;
  /** The project's changes nobody committed: they stay behind. */
  uncommitted: number;
}

/** A copy that was made. */
export interface ProjectCopy {
  path: string;
  name: string;
  copyOf: string;
  branch: string;
  commit: string;
}
