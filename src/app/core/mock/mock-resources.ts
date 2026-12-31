// What each computer has, for `?mock=1` (`GET /api/machines/resources`): a
// Mac with ChatGPT and, with `?mockmachines=1`, a Windows desktop with more
// room and without it.
import type { PeerMachine } from '../machines';
import type { AllResources, ComputerResources, Program, Resources } from '../resources';

const GIB = 1024 ** 3;
const HOUR = 3_600_000;

function program(name: string, label: string, version: string, running?: boolean): Program {
  return { name, label, version, ...(running === undefined ? {} : { running }) };
}

function windows(five: number, week: number) {
  return [
    { key: 'five_hour', label: '5 hours', pct: five, resetsAt: Date.now() + 2 * HOUR },
    { key: 'seven_day', label: 'Weekly', pct: week, resetsAt: Date.now() + 70 * HOUR },
  ];
}

const MAC: Resources = {
  hardware: { cpus: 12, arch: 'arm64', memory: 24 * GIB },
  room: {
    freeMemory: 7.4 * GIB,
    busy: 38,
    freeDisk: 80 * GIB,
    sessions: 5,
    working: 2,
    fits: 9,
  },
  programs: [
    program('git', 'Git', '2.54.0'),
    program('docker', 'Docker', '29.10.2', false),
    program('node', 'Node.js', '24.18.0'),
    program('python', 'Python', '3.14.6'),
    program('cargo', 'Rust', '1.99.1'),
    program('xcode', 'Xcode', '27.3'),
    program('ffmpeg', 'FFmpeg', '8.1.2'),
  ],
  chatgpt: { state: 'ready', plan: 'plus', images: true, windows: windows(7, 5), usedUp: false },
  claude: [{ account: 'Default', windows: windows(42, 10) }],
};

const PC: Resources = {
  hardware: { cpus: 24, arch: 'x86_64', memory: 64 * GIB },
  room: {
    freeMemory: 41 * GIB,
    busy: 4,
    freeDisk: 812 * GIB,
    sessions: 1,
    working: 0,
    fits: 16,
  },
  programs: [
    program('git', 'Git', '2.55.0'),
    program('docker', 'Docker', '29.10.2', true),
    program('node', 'Node.js', '24.18.0'),
    program('dotnet', '.NET', '10.0.101'),
  ],
  chatgpt: { state: 'missing', usedUp: false },
  claude: [{ account: 'Default', windows: windows(42, 10) }],
  held: [
    {
      name: 'test server',
      by: 'storefront/scout',
      note: 'recording the checkout',
      until: Date.now() + HOUR / 2,
    },
  ],
};

/** What this computer and the paired ones have. */
export function mockResources(
  self: { id: string; name: string; os: string },
  peers: readonly PeerMachine[],
): AllResources {
  const there = (p: PeerMachine): ComputerResources => ({
    machine: p.id,
    name: p.name,
    os: p.os,
    online: p.online,
    ...(p.capabilities?.includes('resources')
      ? { has: PC, heardAt: Date.now() - (p.online ? 0 : HOUR) }
      : { silent: 'update' }),
    ...(p.online ? {} : { silent: 'offline' }),
  });
  return {
    here: {
      machine: self.id,
      name: self.name,
      os: self.os,
      online: true,
      heardAt: Date.now(),
      has: MAC,
    },
    machines: peers.map(there),
  };
}
