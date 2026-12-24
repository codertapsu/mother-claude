import { hasWhat, needsOf, needsWords, openChoices } from './computers';
import { AllResources, Resources } from './resources';
import { computersFor } from './team-checks';
import { machineWords } from './teams';

const has = (programs: [string, string, boolean?][], chatgpt = 'missing'): Resources =>
  ({
    hardware: { cpus: 8, memory: 1 },
    room: { freeMemory: 1, sessions: 0, working: 0 },
    programs: programs.map(([name, label, running]) => ({ name, label, running })),
    chatgpt: { state: chatgpt, usedUp: false },
    claude: [],
  }) as unknown as Resources;

describe('a computer by what it has', () => {
  it('reads what is asked for, and leaves names and systems alone', () => {
    expect(needsOf('any')).toEqual({ has: [] });
    expect(needsOf(' os:windows  has:Docker ')).toEqual({ os: 'windows', has: ['docker'] });
    // By any of its names, as the server knows them.
    expect(needsOf('has:Rust has:cargo has:nodejs')).toEqual({ has: ['cargo', 'node'] });
    for (const named of ['', undefined, 'DESKTOP-PC', 'any PC', 'os:windows']) {
      expect(needsOf(named), String(named)).toBeNull();
    }
  });

  it('says it in words', () => {
    expect(machineWords('any')).toBe('any computer');
    expect(machineWords('has:docker has:node')).toBe('any computer with Docker, Node.js');
    expect(machineWords('os:macos has:xcode')).toBe('any Mac computer with Xcode');
    expect(machineWords('any os:linux')).toBe('any Linux computer');
    expect(machineWords('os:windows')).toBe('any Windows computer');
    expect(machineWords('DESKTOP-PC')).toBe('DESKTOP-PC');
    expect(needsWords({ has: ['zig'] })).toBe('any computer with zig');
  });

  it('knows which computers are what is asked for, as each said last', () => {
    const pc = has([['docker', 'Docker', true]], 'ready');
    const off = has([['docker', 'Docker', false]]);
    expect(hasWhat({ has: ['docker'] }, 'windows', pc)).toBe(true);
    expect(hasWhat({ has: ['docker'] }, 'windows', off)).toBe(false);
    expect(hasWhat({ has: ['chatgpt'], os: 'windows' }, 'windows', pc)).toBe(true);
    expect(hasWhat({ has: [], os: 'macos' }, 'windows', pc)).toBe(false);
    expect(hasWhat({ has: ['docker'] }, 'windows', undefined)).toBe(false);

    const known = {
      self: { id: 'me', name: 'Mac', os: 'macos' },
      peers: [
        { id: 'pc', name: 'PC', os: 'windows', online: true },
        { id: 'box', name: 'Box', os: 'linux', online: false },
      ],
      has: (id?: string) => (id === 'pc' ? pc : id === 'box' ? off : has([['xcode', 'Xcode']])),
    };
    const ids = (spec: string) => computersFor(spec, known).map((c) => c.id);
    expect(ids('any')).toEqual(['me', 'pc', 'box']);
    expect(ids('has:docker')).toEqual(['pc']);
    expect(ids('has:xcode')).toEqual(['me']);
    expect(ids('os:windows')).toEqual(['pc']);
  });

  it('offers what some computer has', () => {
    const all = {
      here: {
        machine: 'me',
        has: has([
          ['git', 'Git'],
          ['xcode', 'Xcode'],
        ]),
      },
      machines: [
        {
          machine: 'pc',
          has: has([
            ['docker', 'Docker'],
            ['git', 'Git'],
          ]),
        },
      ],
    } as unknown as AllResources;
    expect(openChoices(all)).toEqual([
      { spec: 'any', label: 'Any of your computers' },
      { spec: 'has:docker', label: 'One with Docker' },
      { spec: 'has:xcode', label: 'One with Xcode' },
    ]);
    expect(openChoices(null).map((c) => c.spec)).toEqual(['any']);
  });
});
