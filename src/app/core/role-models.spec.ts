import { RoleModels, byRules, marksOf, runsWords } from './role-models';

describe('what a role runs with', () => {
  const run = (model: string, effort: string, classes: string[] = [], ruled = false) => ({
    classes,
    model,
    effort,
    reason: '',
    ...(ruled ? { ruled } : {}),
  });

  it('says it, and who chose', () => {
    const both: RoleModels = {
      runs: [run('claude-opus-5-6', 'max', ['implement'], true)],
      chosen: { model: 'claude-opus-5-6', effort: 'max' },
    };
    expect(runsWords(both)).toBe('Runs with claude-opus-5-6 · max, as you chose.');
    const model: RoleModels = {
      runs: [run('opus', 'medium', ['implement', 'fix'], true)],
      chosen: { model: 'opus' },
    };
    expect(runsWords(model)).toBe(
      'Runs with Opus · medium: your model, and the effort your model rules say.',
    );
    const effort: RoleModels = {
      runs: [run('opus', 'max', ['plan'], true)],
      chosen: { effort: 'max' },
    };
    expect(runsWords(effort)).toBe(
      'Runs with Opus · max: your effort, and the model your model rules say.',
    );
  });

  it('says what the model rules come to, for each kind of task', () => {
    const one: RoleModels = { runs: [run('sonnet', 'medium', ['implement', 'test'], true)] };
    expect(runsWords(one)).toBe(
      'Runs with Sonnet · medium: what your model rules say for implementation, test tasks.',
    );
    const two: RoleModels = {
      runs: [run('haiku', 'low', ['search'], true), run('opus', 'high', ['review'], true)],
    };
    expect(runsWords(two)).toBe(
      'Runs with Haiku · low for search tasks, Opus · high for review tasks, as your model rules say.',
    );
    // What a name stands for now.
    const now = (m: string) => (m === 'haiku' ? 'claude-haiku-5-5' : m);
    expect(runsWords({ runs: [two.runs[0]] }, now)).toContain('claude-haiku-5-5 · low');
  });

  it('says why where something else than the rules decides now', () => {
    const why = 'the Opus weekly window is at 97 % (the gate is 85 %): Sonnet at high instead';
    const gated = { ...run('sonnet', 'high', ['review'], true), adjusted: true, reason: why };
    expect(runsWords({ runs: [gated] })).toBe(`Runs with Sonnet · high now: ${why}.`);
    expect(runsWords({ runs: [run('sonnet', 'medium', ['implement'], true), gated] })).toBe(
      'Runs with Sonnet · medium: what your model rules say for implementation tasks. ' +
        `For review tasks Sonnet · high now: ${why}.`,
    );
  });

  it('knows only where it starts for a role that takes any kind of task', () => {
    const any = [run('opus', 'max')];
    expect(runsWords({ runs: any, chosen: { effort: 'max' } })).toBe(
      'Starts with Opus · max: your effort; your model rules choose the model by the kind of each task.',
    );
    expect(runsWords({ runs: any, chosen: { model: 'opus' } })).toBe(
      'Starts with Opus · max: your model; your model rules choose the effort by the kind of each task.',
    );
    expect(runsWords({ runs: any, chosen: { model: 'opus', effort: 'max' } })).toBe(
      'Runs with Opus · max, as you chose.',
    );
  });

  it("says when it is the template's, or not known before the work", () => {
    const own: RoleModels = { runs: [run('opus', 'high', ['implement'])] };
    expect(runsWords(own)).toBe('Runs with Opus · high: the template’s choice.');
    expect(byRules(own)).toBe(false);
    const any: RoleModels = { runs: [run('sonnet', 'medium')] };
    expect(runsWords(any)).toBe(
      'Starts with Sonnet · medium; then your model rules choose by the kind of each task.',
    );
    expect(byRules(any)).toBe(true);
    expect(runsWords({ runs: [] })).toBe('');
    // Nobody said: the rules are what a role goes by.
    expect(byRules(undefined)).toBe(true);
    expect(marksOf({ model: 'opus' })).toEqual({ model: true, effort: false });
    expect(marksOf(undefined)).toEqual({ model: false, effort: false });
  });
});
