import {
  ActivityEvent,
  activityDetail,
  activityIcon,
  activityText,
  normalizeActivityPage,
  normalizeTeamCosts,
} from './activity';

const ev = (over: Partial<ActivityEvent>): ActivityEvent => ({
  at: 1,
  kind: 'team',
  by: 'user (desktop)',
  action: 'start',
  facts: {},
  ...over,
});

const titles: Record<string, string> = { lead: 'Lead', qa: 'QA' };
const say = (e: ActivityEvent) => activityText(e, (id) => titles[id] ?? id);

/** A team's activity read tolerantly, and said in words. */
describe('activity', () => {
  it('reads a page field by field, and leaves out what it cannot read', () => {
    const page = normalizeActivityPage({
      events: [
        { at: 5, kind: 'task', by: 'qa', action: 'claimed', task: 3, title: 'Check', facts: [] },
        { at: 4, kind: 'mystery', by: 'x', action: 'y' },
        { at: 'soon', kind: 'goal', action: 'created' },
        { at: 3, kind: 'message', by: 'lead (lead)', action: 'message', to: 'all', goal: 'x' },
        null,
      ],
      more: 'yes',
    });
    expect(page.more).toBe(false);
    expect(page.events).toEqual([
      { at: 5, kind: 'task', by: 'qa', action: 'claimed', task: 3, title: 'Check', facts: {} },
      { at: 3, kind: 'message', by: 'lead (lead)', action: 'message', to: 'all', facts: {} },
    ]);
    expect(normalizeActivityPage(null)).toEqual({ events: [], more: false });
  });

  it('reads the costs of the goals, every count a number', () => {
    const costs = normalizeTeamCosts({
      goals: [
        { goal: 1, title: 'Sign in', status: 'active', tasks: 2, costUsd: 1.5, completed: '2' },
        { tasks: 1, costUsd: 0.25, status: 'someday' },
        'nothing',
      ],
      total: { tasks: 3, costUsd: 1.75 },
      estimateNote: 'Estimates.',
    });
    expect(costs.goals.map((g) => [g.goal, g.title, g.status, g.tasks, g.completed])).toEqual([
      [1, 'Sign in', 'active', 2, 0],
      [undefined, undefined, undefined, 1, 0],
    ]);
    expect(costs.total?.costUsd).toBe(1.75);
    expect(costs.pending).toBe(0);
    expect(normalizeTeamCosts({}).total).toBeNull();
  });

  it('says what happened, and an action it does not know as it came', () => {
    expect(say(ev({ action: 'role.add', role: 'qa' }))).toBe('added the role QA');
    expect(say(ev({ action: 'role.add' }))).toBe('added the role a role');
    expect(say(ev({ action: 'pause', facts: { now: true } }))).toBe('paused the team now');
    expect(say(ev({ action: 'role.take', role: 'qa', facts: { error: 'role_busy' } }))).toBe(
      'could not give QA to a session',
    );
    expect(
      say(ev({ action: 'remote.start', role: 'qa', facts: { resumed: true, computer: 'PC' } })),
    ).toBe('resumed QA on PC');
    expect(say(ev({ action: 'remote.stop', role: 'qa' }))).toBe('stopped QA on another computer');
    expect(say(ev({ action: 'routine.run', facts: { outcome: 'skipped' } }))).toBe(
      'skipped a routine: its last task is open',
    );
    expect(say(ev({ action: 'routine.run', facts: { outcome: 'later' } }))).toBe('ran a routine');
    expect(say(ev({ action: 'gate', facts: { state: 'timedOut' } }))).toBe(
      'ran the gate of a task: it ran out of time',
    );
    expect(say(ev({ action: 'guard.deny' }))).toBe('was refused a write outside its paths');
    const alone = ev({ action: 'unanswered', facts: { minutes: 10, tool: 'Bash' } });
    expect(say(alone)).toBe('got no answer in 10 minutes and went on without it');
    expect(activityDetail(alone)).toBe('Bash');
    for (const [action, on, off] of [
      ['quick', 'asked for a first version soon', 'asked for its usual care again'],
      ['spread', 'spread its workers over the computers', 'kept its workers on this computer'],
      [
        'unasked',
        'turned off every question in Bypass permissions',
        'asked to be asked again in Bypass permissions',
      ],
    ]) {
      expect(say(ev({ action, facts: { [action]: true } }))).toBe(on);
      expect(say(ev({ action, facts: { [action]: false } }))).toBe(off);
    }
    expect(say(ev({ action: 'suggestion.apply' }))).toBe("applied a suggestion of the lead's");
    expect(say(ev({ kind: 'message', action: 'message', to: 'all' }))).toBe('wrote to every role');
    expect(say(ev({ kind: 'message', action: 'message', to: 'lead' }))).toBe('wrote to Lead');
    expect(say(ev({ kind: 'task', action: 'taken over' }))).toBe('took a task over');
    expect(say(ev({ kind: 'task', action: 'result asked' }))).toBe(
      'asked a role for the result of a task',
    );
    expect(say(ev({ kind: 'goal', action: 'final review' }))).toBe(
      'opened the final review of a goal',
    );
    // Unknown, and never one an object inherits.
    expect(say(ev({ action: 'team.dance' }))).toBe('team.dance');
    expect(say(ev({ kind: 'task', action: 'constructor' }))).toBe('constructor');
    expect(say(ev({ action: 'toString' }))).toBe('toString');
  });

  it('adds what else an event says, and picks its icon', () => {
    expect(activityDetail(ev({ kind: 'task', action: 'status', detail: 'todo → claimed' }))).toBe(
      'todo → claimed',
    );
    expect(
      activityDetail(ev({ action: 'role.change', facts: { fields: ['model', 'effort'] } })),
    ).toBe('model, effort');
    expect(activityDetail(ev({ action: 'gate', facts: { exit: 2 } }))).toBe('exit code 2');
    expect(activityDetail(ev({ action: 'guard.deny', facts: { tool: 'Write' } }))).toBe('Write');
    expect(activityDetail(ev({ action: 'stop' }))).toBe('');
    expect(activityIcon(ev({ kind: 'message', action: 'message' }))).toBe('send');
    expect(activityIcon(ev({ action: 'routine.run' }))).toBe('clock');
    expect(activityIcon(ev({ action: 'remote.result' }))).toBe('monitor');
    expect(activityIcon(ev({ action: 'settings' }))).toBe('agents');
  });
});
