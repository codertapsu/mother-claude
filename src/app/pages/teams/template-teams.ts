// The teams a template names to work for its own (docs/TEAMS.md "Teams that
// work for a team"), as the template editor changes them: pure edits on the
// parsed object, so what this version does not know survives, and the checks
// the server makes on them. By place, as two may be called the same while
// one is being typed.

import { tr } from '../../core/i18n/i18n';
import { MAX_OWNS, MAX_SHARED, MAX_TEAMS, TEAM_SLOT_ID_MAX, TeamSlot } from '../../core/team-links';
import { TeamTemplate } from '../../core/teams';

const isObject = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === 'object' && !Array.isArray(v);
const text = (v: unknown): string => (typeof v === 'string' ? v : '');
const isId = (s: string, max: number) => s.length <= max && /^[a-z0-9]+(-[a-z0-9]+)*$/.test(s);

/** The teams as they are: objects only. */
export function teamsOf(t: TeamTemplate): TeamSlot[] {
  return Array.isArray(t.teams) ? t.teams.filter(isObject).map((s) => s as TeamSlot) : [];
}

function withTeams(t: TeamTemplate, teams: TeamSlot[]): TeamTemplate {
  if (teams.length) return { ...t, teams };
  const next = { ...t };
  delete next.teams;
  return next;
}

/** One more, called `team-<n>`, to be started from `template`. */
export function addTeam(t: TeamTemplate, template: string): TeamTemplate {
  const all = teamsOf(t);
  const taken = new Set(all.map((s) => s.id));
  let n = all.length + 1;
  while (taken.has(`team-${n}`)) n++;
  return withTeams(t, [...all, { id: `team-${n}`, title: tr('Team {n}', { n }), template }]);
}

/** The `n`th with `patch` (a field set to `undefined` is removed). */
export function updateTeam(t: TeamTemplate, n: number, patch: Partial<TeamSlot>): TeamTemplate {
  return withTeams(
    t,
    teamsOf(t).map((s, i) => {
      if (i !== n) return s;
      const next: Record<string, unknown> = { ...s };
      for (const [k, v] of Object.entries(patch)) {
        if (v === undefined) delete next[k];
        else next[k] = v;
      }
      return next as TeamSlot;
    }),
  );
}

export function removeTeam(t: TeamTemplate, n: number): TeamTemplate {
  return withTeams(
    t,
    teamsOf(t).filter((_, i) => i !== n),
  );
}

/** The files its teams share: their globs, as they are. */
export function sharedOf(t: TeamTemplate): string[] {
  return Array.isArray(t.shared) ? t.shared.filter((g) => typeof g === 'string') : [];
}

/** What the server would refuse of them at once. */
export function teamIssues(t: TeamTemplate, add: (path: string, message: string) => void): void {
  const all = teamsOf(t);
  if (sharedOf(t).length > MAX_SHARED) {
    add('shared', tr('At most {n} globs.', { n: MAX_SHARED }));
  }
  if (all.length > MAX_TEAMS) {
    add('teams', tr('At most {n} teams work for one.', { n: MAX_TEAMS }));
  }
  const seen = new Set<string>();
  all.forEach((s, i) => {
    const id = text(s.id);
    if (!isId(id, TEAM_SLOT_ID_MAX)) {
      add(
        `teams[${i}].id`,
        tr('Use lower case letters, digits and - (at most {n}).', { n: TEAM_SLOT_ID_MAX }),
      );
    } else if (seen.has(id)) {
      add(`teams[${i}].id`, tr('Two teams are called {id}.', { id }));
    }
    seen.add(id);
    if (!text(s.title).trim()) add(`teams[${i}].title`, tr('Give the team a title.'));
    if (!text(s.template).trim()) {
      add(`teams[${i}].template`, tr('Choose the template it is started from.'));
    } else if (s.template === t.id) {
      add(
        `teams[${i}].template`,
        tr('A team that works for another leads none: start it from another template.'),
      );
    }
    if (Array.isArray(s.owns) && s.owns.length > MAX_OWNS) {
      add(`teams[${i}].owns`, tr('At most {n} globs.', { n: MAX_OWNS }));
    }
  });
}
