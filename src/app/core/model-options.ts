import { MODELS } from './capacity';
import type { ChatGptModel } from './chatgpt';
import { tr } from './i18n/i18n';
import type { LaunchDefaults, ModelOption } from './models';

/**
 * The models a form offers (`mc-model-select`): Claude's as Claude Code lists
 * them for the account (`GET /api/defaults`), ChatGPT's as Codex lists them
 * for its plan (`GET /api/chatgpt/models`). Neither is a list of ours: a new
 * model is there once they name it.
 */

/** Effort levels the CLI accepts; the server's list overrides this. */
export const FALLBACK_EFFORTS: readonly string[] = ['low', 'medium', 'high', 'xhigh', 'max'];

export interface ModelEntry {
  /** What is sent: a model's id, or a name for the newest of its kind. */
  value: string;
  label: string;
  /** Its name and what it is good for, as its maker says. */
  title: string;
}

/** Models under a heading ('': none). */
export interface ModelGroup {
  label: string;
  models: ModelEntry[];
}

/** A name that goes on to mean the next model of its kind (`opus`). */
function isNewest(m: ModelOption): boolean {
  return m.newest !== undefined || (MODELS as readonly string[]).includes(m.value);
}

function newestLabel(m: ModelOption): string {
  return m.newest
    ? tr('Newest {kind} ({model})', { kind: m.label, model: m.newest })
    : tr('Newest {kind}', { kind: m.label });
}

function titleOf(id: string, name: string, description: string | undefined): string {
  return [name === id ? '' : name, description ?? ''].filter(Boolean).join(' — ');
}

/** What is chosen stays choosable, and says so when it is on no list. */
function withChosen(groups: ModelGroup[], chosen: string, known: boolean): ModelGroup[] {
  const offered = groups.some((g) => g.models.some((m) => m.value === chosen));
  if (!chosen || offered) return groups;
  const label = known ? tr('{model} (not offered)', { model: chosen }) : chosen;
  const models = [{ value: chosen, label, title: '' }];
  return [...groups, { label: known ? tr('Chosen now') : '', models }];
}

/**
 * Claude's models for a select: each by its id, the names that always mean
 * the newest of their kind, then the older ones; `chosen` always among them.
 * `without`: a name (`opus`) left out, with the model it means now: what a
 * model falls back to is another one.
 */
export function claudeModels(
  d: LaunchDefaults | null | undefined,
  chosen = '',
  without = '',
): ModelGroup[] {
  const not = without ? [without, modelNow(d, without)] : [];
  const list = (d?.models ?? []).filter((m) => !not.includes(m.value));
  const exact = (older: boolean): ModelEntry[] =>
    list
      .filter((m) => !isNewest(m) && !!m.older === older)
      .map((m) => ({
        value: m.value,
        label: m.value,
        title: titleOf(m.value, m.label, m.description),
      }));
  const newest = list
    .filter(isNewest)
    .map((m) => ({ value: m.value, label: newestLabel(m), title: m.description ?? '' }));
  const groups = [
    { label: tr('Models'), models: exact(false) },
    { label: tr('Always the newest'), models: newest },
    { label: tr('Older models'), models: exact(true) },
  ].filter((g) => g.models.length > 0);
  return withChosen(groups, chosen, !!d?.modelsRead);
}

/** ChatGPT's models for a select, `chosen` always among them. */
export function chatGptModels(models: readonly ChatGptModel[], chosen = ''): ModelGroup[] {
  const entries = models.map((m) => ({
    value: m.id,
    label: m.id,
    title: titleOf(m.id, m.name, m.description),
  }));
  const groups = entries.length ? [{ label: '', models: entries }] : [];
  return withChosen(groups, chosen, entries.length > 0);
}

/** The efforts to offer: what the model takes, and the one set now, which
 * would be sent unseen otherwise. */
export function withEffort(takes: readonly string[], now: string | undefined): readonly string[] {
  return now && !takes.includes(now) ? [...takes, now] : takes;
}

/** Whether Claude Code listed its models and `model` is none of them: it may
 * not run. */
export function notOffered(d: LaunchDefaults | null | undefined, model: string): boolean {
  return !!model && !!d?.modelsRead && !d.models.some((m) => m.value === model);
}

/** What to say of a Claude model a template or a policy names that Claude
 * Code does not list ('' when it does, or nobody could say). */
export function claudeModelProblem(d: LaunchDefaults | null | undefined, model: string): string {
  return notOffered(d, model)
    ? tr('Claude Code does not list {model} for this account: it may not run.', { model })
    : '';
}

/** … and of one of ChatGPT's. */
export function chatGptModelProblem(models: readonly ChatGptModel[], model: string): string {
  return model && models.length && !models.some((m) => m.id === model)
    ? tr('ChatGPT does not list {model} for this plan: it may not run.', { model })
    : '';
}

/** What a session runs on that names no model: the settings' choice, else
 * Claude Code's own ('' while nobody said). */
export function usualModel(d: LaunchDefaults | null | undefined): string {
  return d?.model || d?.usual || '';
}

/** The model `model` means now: a name's newest, an id itself. */
export function modelNow(d: LaunchDefaults | null | undefined, model: string): string {
  return d?.models.find((m) => m.value === model)?.newest ?? model;
}

/** The efforts `model` takes, the least first: none for one without levels,
 * every one while nobody said (also for no model). */
export function claudeEfforts(
  d: LaunchDefaults | null | undefined,
  model: string,
): readonly string[] {
  const own = model ? d?.models.find((m) => m.value === model)?.efforts : undefined;
  return own ?? (d?.efforts?.length ? d.efforts : FALLBACK_EFFORTS);
}
