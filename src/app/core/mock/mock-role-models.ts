// Dev-only: what a role of the mock's teams runs with (`orchestration/router.rs`,
// `routes/sheet.rs`): what the person chose for it, else what the mock's
// routing policy says for the kinds of tasks it takes, else its template's
// default. Never bundled in production builds.

import { ModelChoice, RoutingPolicy } from '../capacity';
import { ChosenMarks, RoleChosen, RoleModels, RoleRuns } from '../role-models';
import {
  RoleDef,
  RoleOverride,
  TeamTemplate,
  applyOverrides,
  byChatGpt,
  settleRole,
} from '../teams';

/** A first version soon: nobody works above it (`QUICK_EFFORT`), but for an
 * effort the person chose. */
const QUICK_EFFORT = 'high';

const capped = (c: ModelChoice, quick: boolean): ModelChoice =>
  quick && ['xhigh', 'max'].includes(c.effort ?? '') ? { ...c, effort: QUICK_EFFORT } : c;

/** The model and effort `o` names: a choice. */
export function chosenIn(o: RoleOverride | undefined): RoleChosen {
  return { ...(o?.model ? { model: o.model } : {}), ...(o?.effort ? { effort: o.effort } : {}) };
}

/** What the person chose for a role once they gave it as it is `now`
 * (`roster::chosen_from`): what they `changed` is their choice, unless
 * `said` gives it back to their model rules. */
export function chosenNow(
  said: ChosenMarks | undefined,
  was: RoleChosen | undefined,
  now: RoleDef,
  changed: readonly string[],
): RoleChosen {
  const out: RoleChosen = {};
  for (const key of ['model', 'effort'] as const) {
    const theirs = said?.[key] ?? (changed.includes(key) || !!was?.[key]);
    if (theirs && now[key]) out[key] = now[key];
  }
  return out;
}

/** What each role of a team started from `t` so would run with. */
export function modelsOf(
  t: TeamTemplate,
  overrides: Readonly<Record<string, RoleOverride>>,
  policy: RoutingPolicy,
  quick: boolean,
): Record<string, RoleModels> {
  const out: Record<string, RoleModels> = {};
  const settled = t.roles.map((r) => settleRole(r, overrides[r.id]?.assistant === 'chatgpt'));
  for (const r of applyOverrides(settled, overrides)) {
    const chosen = chosenIn(overrides[r.id]);
    const theirs = byChatGpt(r);
    const kinds: (string | null)[] = r.lead ? ['plan'] : theirs ? [] : [...(r.classes ?? [])];
    const runs: RoleRuns[] = [];
    for (const kind of kinds.length ? kinds : [null]) {
      const rule = kind && !theirs ? policy.classes[kind] : undefined;
      const usual = capped(rule ?? { model: r.model ?? 'sonnet', effort: r.effort }, quick);
      const { model, effort } = { ...usual, ...chosen };
      const same = runs.find(
        (x) => x.model === model && x.effort === effort && !!x.ruled === !!rule,
      );
      if (same && kind) same.classes.push(kind);
      if (same) continue;
      runs.push({
        classes: kind ? [kind] : [],
        model,
        ...(effort ? { effort } : {}),
        reason: rule ? `the policy for ${kind} tasks` : "the role's default",
        ...(rule ? { ruled: true } : {}),
      });
    }
    out[r.id] = { runs, ...(chosen.model || chosen.effort ? { chosen } : {}) };
  }
  return out;
}
