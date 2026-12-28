/** What a role runs with in its team, and what of it the person chose
 * (docs/TEAMS.md "What a role runs with"): the server decides; here are its
 * answers and their words. */

import { choiceLabel, taskClassLabel } from './capacity';
import { tr } from './i18n/i18n';

/** What the person chose for a role in its team: its model, its effort, or
 * both. */
export interface RoleChosen {
  model?: string;
  effort?: string;
}

/** Which of the two they chose. */
export interface ChosenMarks {
  model?: boolean;
  effort?: boolean;
}

/** What a role would run tasks of some kinds with. */
export interface RoleRuns {
  /** The kinds of tasks; none: whatever it gets. */
  classes: string[];
  model: string;
  effort?: string;
  /** Why, in the server's words. */
  reason: string;
  /** The person's model rules name these kinds. */
  ruled?: boolean;
  /** Something else than those rules, or the role's default, decided it now:
   * `reason` says what. */
  adjusted?: boolean;
}

/** What a role of a team started so would run with (`POST
 * /api/teams/models`). */
export interface RoleModels {
  runs: RoleRuns[];
  chosen?: RoleChosen;
}

export function marksOf(chosen: RoleChosen | undefined): ChosenMarks {
  return { model: !!chosen?.model, effort: !!chosen?.effort };
}

/** Whether the person's model rules have a say in what a role runs with. */
export function byRules(m: RoleModels | undefined): boolean {
  return !m || m.runs.some((r) => !!r.ruled || !r.classes.length);
}

/** What a role of a team started so runs with, and who says so: a sentence or
 * more. `now`: the model a name stands for today. */
export function runsWords(m: RoleModels, now: (model: string) => string = (x) => x): string {
  const kinds = (r: RoleRuns) => r.classes.map(taskClassLabel).join(', ');
  const choice = (r: RoleRuns) => choiceLabel({ model: now(r.model), effort: r.effort });
  // Not what those rules say, or its default: the server says why.
  const other = m.runs
    .filter((r) => r.adjusted)
    .map((r) =>
      m.runs.length > 1
        ? tr('For {kinds} tasks {choice} now: {why}.', {
            kinds: kinds(r),
            choice: choice(r),
            why: r.reason,
          })
        : tr('Runs with {choice} now: {why}.', { choice: choice(r), why: r.reason }),
    );
  const [one, ...more] = m.runs.filter((r) => !r.adjusted);
  if (!one) return other.join(' ');
  const said = (): string => {
    const { model, effort } = marksOf(m.chosen);
    if (model && effort) return tr('Runs with {choice}, as you chose.', { choice: choice(one) });
    if (!one.classes.length) return starts(choice(one), { model, effort });
    const all =
      m.runs.length > 1
        ? [one, ...more]
            .map((r) => tr('{choice} for {kinds} tasks', { choice: choice(r), kinds: kinds(r) }))
            .join(', ')
        : choice(one);
    if (model) {
      return tr('Runs with {choice}: your model, and the effort your model rules say.', {
        choice: all,
      });
    }
    if (effort) {
      return tr('Runs with {choice}: your effort, and the model your model rules say.', {
        choice: all,
      });
    }
    if (more.length) return tr('Runs with {choice}, as your model rules say.', { choice: all });
    return one.ruled
      ? tr('Runs with {choice}: what your model rules say for {kinds} tasks.', {
          choice: choice(one),
          kinds: kinds(one),
        })
      : tr('Runs with {choice}: the template’s choice.', { choice: choice(one) });
  };
  return [said(), ...other].join(' ');
}

/** … of a role that takes any kind of task: only its first moments are known. */
function starts(choice: string, { model, effort }: ChosenMarks): string {
  if (model) {
    return tr(
      'Starts with {choice}: your model; your model rules choose the effort by the kind of each task.',
      { choice },
    );
  }
  if (effort) {
    return tr(
      'Starts with {choice}: your effort; your model rules choose the model by the kind of each task.',
      { choice },
    );
  }
  return tr('Starts with {choice}; then your model rules choose by the kind of each task.', {
    choice,
  });
}
