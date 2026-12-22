import { ApiError } from './api.service';
import {
  ChecksAsk,
  KnownComputers,
  checksElsewhere,
  computersFor,
  fileName,
  gateLanes,
  gateSplit,
  packageOutdated,
} from './team-checks';
import { GateRun, GateStep, GoalPackage, TeamGoal } from './teams';

const all: KnownComputers = {
  self: { id: 'mac', name: 'MacBook', os: 'macos' },
  peers: [
    { id: 'pc', name: 'DESKTOP-PC', os: 'windows', online: true },
    { id: 'lap', name: 'Laptop', os: 'windows', online: false },
    { id: 'mini', name: 'Mac mini', os: 'macos', online: true },
  ],
};
const ids = (spec: string, of = all) => computersFor(spec, of).map((c) => c.id);

const refusal = (code: string, extra: Record<string, unknown>) =>
  new ApiError('Say which.', 409, 'http', code, undefined, undefined, extra);

const step = (over: Partial<GateStep>): GateStep => ({
  check: 'a',
  cmd: 'npm test',
  state: 'queued',
  ...over,
});
const run = (steps: GateStep[], over: Partial<GateRun> = {}): GateRun => ({
  run: 1,
  state: 'queued',
  cmd: 'npm test',
  queuedAt: 1,
  steps,
  ...over,
});

describe('computersFor', () => {
  it('offers what a check names, this computer first, as the server settles it', () => {
    expect(ids('os:windows')).toEqual(['pc', 'lap']);
    expect(ids('os:macos')).toEqual(['mac', 'mini']);
    expect(ids('os:linux')).toEqual([]);
    // A computer by its name, however it is written, or by its id.
    expect(ids('desktop-pc')).toEqual(['pc']);
    expect(ids('mini')).toEqual(['mini']);
    expect(ids('MacBook')).toEqual(['mac']);
    expect(ids('Old PC')).toEqual([]);
    expect(computersFor('os:windows', all)[1]).toEqual({
      id: 'lap',
      name: 'Laptop',
      online: false,
      here: false,
    });
  });

  it('knows which checks name a computer and have something to run', () => {
    const checks = [
      { id: 'a', cmd: 'npm test' },
      { id: 'b', cmd: 'npm test', machine: 'os:windows' },
      { id: 'c', cmd: ' ', machine: 'os:windows' },
    ];
    expect(checksElsewhere({ checks }).map((c) => c.id)).toEqual(['b']);
    expect(checksElsewhere(undefined)).toEqual([]);
  });
});

describe('ChecksAsk', () => {
  it('asks for a computer, then for the commands, and sends every answer along', () => {
    const ask = new ChecksAsk();
    const which = refusal('choose_computer', {
      check: 'win',
      computers: [
        { id: 'pc', name: 'DESKTOP-PC', online: true },
        { id: 'lap', name: 'Laptop', online: false },
      ],
    });
    expect(ask.answer()).toEqual({});
    expect(ask.asked(which)).toBe(true);
    expect(ask.computer()?.computers.map((c) => c.name)).toEqual(['DESKTOP-PC', 'Laptop']);
    ask.choose('lap');
    expect(ask.computer()).toBeNull();
    expect(ask.answer()).toEqual({ checkMachines: { win: 'lap' } });

    const confirm = refusal('confirm_command', {
      command: 'npm test',
      sha256: 'abc',
      commands: [
        { id: 'win', title: 'Windows', cmd: 'npm test', computer: 'Laptop', machine: 'lap' },
        { id: 'pkg', title: '', cmd: 'make', files: ['out/*', 7] },
      ],
    });
    expect(ask.asked(confirm)).toBe(true);
    expect(ask.command()?.commands).toEqual([
      { id: 'win', title: 'Windows', cmd: 'npm test', computer: 'Laptop', machine: 'lap' },
      { id: 'pkg', cmd: 'make', files: ['out/*'] },
    ]);
    expect(ask.answer('abc')).toEqual({ acceptCommand: 'abc', checkMachines: { win: 'lap' } });
    // The same question again after its answer is a refusal, said as one.
    expect(ask.asked(confirm, 'abc')).toBe(false);
    expect(ask.asked(which)).toBe(false);
    expect(ask.asked(new Error('off'))).toBe(false);
    ask.clear();
    expect(ask.answer()).toEqual({});
  });
});

describe('a run by computer', () => {
  const pc = { machine: 'pc', machineName: 'DESKTOP-PC' };
  const waits = { why: 'DESKTOP-PC is offline.', since: 5 };

  it('goes by lanes, each waiting for its own computer', () => {
    const alone = run([step({ check: 'a' }), step({ check: 'b' })]);
    expect(gateSplit(alone)).toBe(false);
    expect(gateLanes(alone).map((l) => [l.machine, l.steps.length])).toEqual([['', 2]]);

    const g = run([
      step({ check: 'a', state: 'passed' }),
      step({ check: 'win', ...pc, waits }),
      step({ check: 'pkg', ...pc, waits }),
      step({ check: 'b', state: 'running' }),
    ]);
    expect(gateSplit(g)).toBe(true);
    const [here, there] = gateLanes(g);
    expect([here.machine, here.steps.map((s) => s.check), here.waits]).toEqual([
      '',
      ['a', 'b'],
      undefined,
    ]);
    expect([there.name, there.steps.length, there.waits, there.filesOnly]).toEqual([
      'DESKTOP-PC',
      2,
      waits,
      false,
    ]);
  });

  it('tells a wait for files only, and none once it runs or the run is over', () => {
    const coming = { files: 1, bytes: 9 };
    const files = run([step({ ...pc, waits, coming, exit: 0 })]);
    expect(gateLanes(files)[0].filesOnly).toBe(true);
    const runs = run([
      step({ check: 'a', ...pc, state: 'running' }),
      step({ check: 'b', ...pc, waits }),
    ]);
    expect(gateLanes(runs)[0].waits).toBeUndefined();
    const over = run([step({ ...pc, waits })], { state: 'cancelled' });
    expect(gateLanes(over)[0].waits).toBeUndefined();
    expect(gateLanes(undefined)).toEqual([]);
  });
});

describe('packages', () => {
  it('are named by their file, and outdated once the change moved on', () => {
    expect(fileName('out/x64/app.msi')).toBe('app.msi');
    const p = { commit: 'aaa' } as GoalPackage;
    const goal = (head?: string) => ({ review: head ? { head } : undefined }) as TeamGoal;
    expect(packageOutdated(goal('aaa'), p)).toBe(false);
    expect(packageOutdated(goal('bbb'), p)).toBe(true);
    expect(packageOutdated(goal(), p)).toBe(false);
  });
});
