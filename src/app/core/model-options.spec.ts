import type { ChatGptModel } from './chatgpt';
import { MOCK_MODELS } from './mock/fixtures';
import {
  FALLBACK_EFFORTS,
  chatGptModelProblem,
  chatGptModels,
  claudeEfforts,
  claudeModelProblem,
  claudeModels,
  modelNow,
  notOffered,
  usualModel,
  withEffort,
} from './model-options';
import type { LaunchDefaults } from './models';

const defaults = (over: Partial<LaunchDefaults> = {}): LaunchDefaults => ({
  models: MOCK_MODELS,
  modelsRead: true,
  usual: 'claude-opus-5-6',
  ...over,
});
const words = (groups: { label: string; models: { label: string }[] }[]) =>
  groups.map((g) => `${g.label}: ${g.models.map((m) => m.label).join(', ')}`);

describe('the models a form offers', () => {
  it('names each model Claude Code lists by its id, then the newest, then the older ones', () => {
    expect(words(claudeModels(defaults()))).toEqual([
      'Models: claude-opus-5-6, claude-fable-5-2, claude-sonnet-5-6, claude-haiku-5-5',
      'Always the newest: Newest Opus (claude-opus-5-6), Newest Fable (claude-fable-5-2), Newest Sonnet (claude-sonnet-5-6), Newest Haiku (claude-haiku-5-5)',
      'Older models: claude-opus-4-6, claude-haiku-4-5-20251001',
    ]);
    // What a session is started with, and what the model is good for.
    const [models, newest] = claudeModels(defaults());
    expect(newest.models[0].value).toBe('opus');
    expect(models.models[0].title).toBe('Opus 5.6 — For complex work');
  });

  it('keeps what was chosen before, and says when nobody offers it', () => {
    const last = (d: LaunchDefaults | null, chosen: string) => claudeModels(d, chosen).at(-1);
    expect(last(defaults(), 'claude-opus-4-1')).toEqual({
      label: 'Chosen now',
      models: [{ value: 'claude-opus-4-1', label: 'claude-opus-4-1 (not offered)', title: '' }],
    });
    expect(notOffered(defaults(), 'claude-opus-4-1')).toBe(true);
    expect(claudeModelProblem(defaults(), 'claude-opus-4-1')).toBe(
      'Claude Code does not list claude-opus-4-1 for this account: it may not run.',
    );
    expect(claudeModelProblem(defaults(), 'opus') + claudeModelProblem(null, 'x')).toBe('');
    // One that is listed is there once, a name too.
    expect(claudeModels(defaults(), 'opus')).toEqual(claudeModels(defaults()));
    expect(notOffered(defaults(), 'opus')).toBe(false);
    // Nobody could say what there is: nothing is said against it.
    const unread = defaults({ models: [], modelsRead: false });
    expect(claudeModels(unread, 'claude-opus-4-1')).toEqual([
      { label: '', models: [{ value: 'claude-opus-4-1', label: 'claude-opus-4-1', title: '' }] },
    ]);
    expect(notOffered(unread, 'claude-opus-4-1')).toBe(false);
    expect(claudeModels(null, '')).toEqual([]);
  });

  it("shows an older server's names, which say nothing of the model", () => {
    const old: LaunchDefaults = { models: [{ value: 'opus', label: 'Opus' }] };
    expect(words(claudeModels(old))).toEqual(['Always the newest: Newest Opus']);
    expect(modelNow(old, 'opus')).toBe('opus');
  });

  it('leaves out what a model cannot stand in for: itself, by either name', () => {
    const values = claudeModels(defaults(), '', 'opus').flatMap((g) =>
      g.models.map((m) => m.value),
    );
    // An older one of its kind can.
    expect(values.filter((v) => v.includes('opus'))).toEqual(['claude-opus-4-6']);
    expect(values).toContain('claude-sonnet-5-6');
  });

  it("names ChatGPT's by their ids too", () => {
    const model = (id: string, name: string): ChatGptModel => ({
      id,
      name,
      description: 'For complex work',
      efforts: [],
      defaultEffort: 'medium',
      isDefault: false,
      seesPictures: true,
    });
    const two = [model('gpt-6.3-astra', 'GPT-6.3-Astra'), model('gpt-6-luna', 'GPT-6-Luna')];
    expect(words(chatGptModels(two))).toEqual([': gpt-6.3-astra, gpt-6-luna']);
    expect(chatGptModels(two)[0].models[0].title).toBe('GPT-6.3-Astra — For complex work');
    expect(words(chatGptModels(two, 'ChatGptAstra')).at(-1)).toBe(
      'Chosen now: ChatGptAstra (not offered)',
    );
    expect(chatGptModels([], '')).toEqual([]);
    expect(chatGptModelProblem(two, 'ChatGptAstra')).toContain(
      'ChatGPT does not list ChatGptAstra',
    );
    expect(chatGptModelProblem(two, 'gpt-6-luna') + chatGptModelProblem([], 'x')).toBe('');
  });

  it('knows which model runs when none is named, and the efforts one takes', () => {
    expect(usualModel(defaults())).toBe('claude-opus-5-6');
    expect(usualModel(defaults({ model: 'sonnet' }))).toBe('sonnet');
    expect(modelNow(defaults(), 'sonnet')).toBe('claude-sonnet-5-6');
    expect(claudeEfforts(defaults(), 'claude-opus-4-6')).toEqual(['low', 'medium', 'high', 'max']);
    expect(claudeEfforts(defaults(), 'claude-haiku-4-5-20251001')).toEqual([]);
    // Nobody said: every one.
    expect(claudeEfforts(defaults(), '')).toEqual(FALLBACK_EFFORTS);
    expect(claudeEfforts(null, 'opus')).toEqual(FALLBACK_EFFORTS);
    expect(claudeEfforts(defaults({ efforts: ['low'] }), 'claude-x')).toEqual(['low']);
    // The one set now is there to see, whatever the model takes.
    expect(withEffort(['low', 'high'], 'max')).toEqual(['low', 'high', 'max']);
    expect(withEffort(['low', 'high'], 'low')).toEqual(['low', 'high']);
    expect(withEffort([], undefined)).toEqual([]);
  });
});
